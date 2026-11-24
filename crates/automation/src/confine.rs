//! File access confinement for agents (`filmcraft-cli mcp --automation-read-root DIR
//! --automation-write-root DIR`, AGENTS.md rule 18): an agent may read files only under a read
//! root or a write root, and write files only under a write root.
//!
//! Every engine command an agent sends ([`crate::FilmcraftMcp::run`]: `command_run`, each step of
//! `command_batch`, `media_import`, an `engine.execute` sent through `ui_control`) is checked
//! before it runs, after its relative paths were made absolute ([`crate::paths`]):
//!
//! * the file parameters of the commands that read or write files (tables below) must name paths
//!   inside the roots, symbolic links resolved and no `..`;
//! * any other absolute path (`/…`, `~…`, `C:\…`, `file:…`) anywhere in the parameters must be
//!   inside the read roots, or the write roots for a command that writes;
//! * commands that write where they are not told (Save without `path`, starting the Export
//!   Queue) are checked against where they would write, looked up first ([`Lookup`]);
//! * commands that write to a default place when their output is left out (exports, proxies,
//!   extracted audio, voice-over, generated speech) need the output while confined;
//! * commands that run other programs, open the Finder or write preview renders to the scratch
//!   folders are refused.
//!
//! Not covered: media a project or interchange file opened inside the roots refers to is read
//! where that file says (as the project's own links); FilmCraft's own data folder (presets,
//! caches, recovery journal) is the app's, not the agent's. In bridge mode the input tools
//! (`ui_click`, `ui_key`, `ui_type`, `ui_drag`) act as a user in the app's own dialogs.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

/// The folders an agent may read and write.
#[derive(Clone, Debug)]
pub struct Confinement {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
}

/// What must be looked up before an implicitly writing command may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// The open project's file (`project.inspect` → `path`).
    ProjectFile,
    /// Every output of the Export Queue (`export.queue.list` → `items[].path`).
    QueueOutputs,
}

/// Commands that run other programs, open other applications or write preview renders and
/// deleted files where the agent can't name them.
const REFUSED: &[&str] = &[
    "link.configure",
    "file.reveal",
    "file.autoSaveNow",
    "sequence.renderEffectsInToOut",
    "sequence.renderInToOut",
    "sequence.renderSelection",
    "sequence.renderAudio",
    "sequence.deleteRenderFiles",
    "sequence.deleteRenderFilesInToOut",
    "mediaBrowser.roots",
];

/// Commands that read files named by these parameters.
const READS: &[(&str, &[&str])] = &[
    ("file.open", &["path"]),
    ("file.import", &["path", "paths"]),
    ("file.importImageSequence", &["path"]),
    ("file.importAaf", &["path"]),
    ("file.importFromMediaBrowser", &["paths"]),
    ("file.mediaPropertiesFile", &["path"]),
    ("file.newProjectFromTemplate", &["template"]),
    ("edit.pasteMedia", &["paths"]),
    ("media.relink", &["path"]),
    ("media.replaceFootage", &["path"]),
    ("media.attachProxies", &["path", "paths"]),
    ("media.reconnectFullRes", &["path"]),
    ("media.search", &["folder"]),
    ("media.autoRelink", &["folder", "from", "to"]),
    ("captions.import", &["path"]),
    ("labels.importPreset", &["path"]),
    ("lut.import", &["path"]),
    ("lumetri.setInputLut", &["path"]),
    ("lumetri.setLook", &["path"]),
    ("graphics.newFromFile", &["path"]),
    ("graphics.template.install", &["path"]),
    ("shortcuts.import", &["path"]),
    ("presets.import", &["path"]),
    ("export.presets.import", &["path"]),
    ("mediaBrowser.list", &["path"]),
    ("mediaBrowser.navigate", &["path"]),
    ("mediaBrowser.select", &["paths"]),
    ("mediaBrowser.favorite", &["path"]),
    ("mediaBrowser.import", &["paths"]),
    ("mediaBrowser.openInSource", &["path"]),
    ("mediaBrowser.probe", &["path"]),
    ("link.import", &["path"]),
    ("link.relink", &["path"]),
    ("link.replace", &["path"]),
];

/// Commands that write files named by these parameters.
const WRITES: &[(&str, &[&str])] = &[
    ("file.save", &["path"]),
    ("file.saveAs", &["path"]),
    ("file.saveCopy", &["path"]),
    ("file.saveAsTemplate", &["path"]),
    ("file.exportMedia", &["path"]),
    ("file.exportFrame", &["path"]),
    ("file.exportInterchange", &["path"]),
    ("file.exportEdl", &["path"]),
    ("file.exportSelectionProject", &["path"]),
    ("file.exportAle", &["path"]),
    ("file.exportOtio", &["path"]),
    ("file.exportFcp7Xml", &["path"]),
    ("file.exportFcpxml", &["path"]),
    ("file.exportAaf", &["path"]),
    ("file.exportOmf", &["path"]),
    ("file.exportGraphicsTemplate", &["path"]),
    ("file.projectManager", &["destination"]),
    ("file.projectSettings.scratchDisks", &["captured", "videoPreviews", "audioPreviews", "autoSave"]),
    ("markers.exportCsv", &["path"]),
    ("captions.export", &["path"]),
    ("labels.exportPreset", &["path"]),
    ("lumetri.exportCube", &["path"]),
    ("lumetri.presetThumbnails", &["path"]),
    ("lut.export", &["path"]),
    ("graphics.template.export", &["path"]),
    ("graphics.template.thumbnail", &["path"]),
    ("shortcuts.export", &["path"]),
    ("presets.export", &["path"]),
    ("export.presets.export", &["path"]),
    ("export.queue.add", &["path"]),
    ("export.quick", &["path"]),
    ("export.resolve", &["path"]),
    ("clip.extractAudio", &["dir"]),
    ("media.createProxies", &["destination"]),
    ("project.ingestSettings", &["destination"]),
    ("audio.voiceover.stop", &["dir"]),
    ("tts.create", &["dir"]),
    ("tts.edit", &["dir"]),
    ("tts.preview", &["path"]),
    ("prefs.set", &[]),
];

/// Writing commands whose output, left out, goes to a default place: it must be given.
const NEED_OUTPUT: &[&str] = &[
    "file.saveAsTemplate",
    "file.exportMedia",
    "file.exportFrame",
    "file.projectManager",
    "export.queue.add",
    "export.quick",
    "clip.extractAudio",
    "media.createProxies",
    "project.ingestSettings",
    "tts.create",
    "tts.edit",
];

/// Reading commands that act on something the agent did not name (the Media Browser's selection,
/// its history) when their path is left out.
const NEED_INPUT: &[&str] = &["file.importFromMediaBrowser", "mediaBrowser.list", "mediaBrowser.navigate", "mediaBrowser.import", "mediaBrowser.openInSource"];

/// Control-channel methods that run an engine command (`{command, params}`).
const ENGINE_METHODS: &[&str] = &["engine.execute", "ui.menu.invoke"];

fn keys_of(table: &[(&str, &'static [&'static str])], id: &str) -> Option<&'static [&'static str]> {
    table.iter().find(|(c, _)| *c == id).map(|(_, k)| *k)
}

fn root_err(msg: String) -> String {
    format!("{msg} (file access is confined by --automation-read-root / --automation-write-root)")
}

impl Confinement {
    /// Roots that must exist (each resolved to its real path). Write roots may also be read.
    pub fn new(read: &[PathBuf], write: &[PathBuf]) -> Result<Self, String> {
        let real = |p: &PathBuf| {
            let real = p.canonicalize().map_err(|e| format!("automation root {}: {e}", p.display()))?;
            if real.is_dir() { Ok(real) } else { Err(format!("automation root {}: not a folder", p.display())) }
        };
        let read = read.iter().map(real).collect::<Result<Vec<_>, _>>()?;
        let write = write.iter().map(real).collect::<Result<Vec<_>, _>>()?;
        Ok(Self { read, write })
    }

    /// The roots as text, for the server's instructions and errors.
    pub fn describe(&self) -> String {
        let list = |v: &[PathBuf]| if v.is_empty() { "none".to_string() } else { v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ") };
        format!("read under {} (and the write roots); write under {}", list(&self.read), list(&self.write))
    }

    fn roots(&self, access: Access) -> impl Iterator<Item = &PathBuf> {
        let read = if access == Access::Read { &self.read[..] } else { &[] };
        read.iter().chain(&self.write)
    }

    /// `path` resolved, if it is inside the roots for `access`.
    pub fn check(&self, path: &str, access: Access) -> Result<PathBuf, String> {
        let kind = if access == Access::Read { "read" } else { "write" };
        let denied = |why: &str| {
            let roots: Vec<String> = self.roots(access).map(|r| r.display().to_string()).collect();
            let roots = if roots.is_empty() { "none".to_string() } else { roots.join(", ") };
            root_err(format!("cannot {kind} `{path}`: {why}; the {kind} roots are {roots}"))
        };
        let text = path.trim();
        let text = text.strip_prefix("file://").unwrap_or(text);
        let p = Path::new(text);
        if !p.is_absolute() {
            return Err(denied("give an absolute path"));
        }
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(denied("`..` is not allowed"));
        }
        let real = resolve(p).ok_or_else(|| denied("it can't be resolved"))?;
        if self.roots(access).any(|r| real.starts_with(r)) { Ok(real) } else { Err(denied("it is outside them")) }
    }

    /// Check engine command `id` with `params` before it runs. Returns what must still be looked
    /// up and passed to [`Confinement::check_lookup`] for a command that writes implicitly.
    pub fn check_command(&self, id: &str, params: &Value) -> Result<Option<Lookup>, String> {
        if REFUSED.contains(&id) || (id == "link.replace" && params.get("open").and_then(Value::as_bool) == Some(true)) {
            return Err(root_err(format!("`{id}` is not available while file access is confined")));
        }
        if id == "media.makeOffline" && params.get("deleteFiles").and_then(Value::as_bool) == Some(true) {
            return Err(root_err("`media.makeOffline` with `deleteFiles` is not available while file access is confined".into()));
        }
        let (named, access) = match (keys_of(WRITES, id), keys_of(READS, id)) {
            (Some(k), _) => (k, Access::Write),
            (None, Some(k)) => (k, Access::Read),
            (None, None) => (&[][..], Access::Read),
        };
        let mut given = false;
        for key in named {
            let Some(v) = params.get(*key).filter(|v| !v.is_null()) else { continue };
            let list: Vec<&Value> = match v {
                Value::Array(a) => a.iter().collect(),
                v => vec![v],
            };
            for p in list {
                match p.as_str() {
                    // a template may be named instead of given as a file
                    Some(s) if id == "file.newProjectFromTemplate" && !s.contains(['/', '\\']) => {}
                    Some(s) => {
                        self.check(s, access)?;
                        given = true;
                    }
                    None => return Err(format!("`{id}`: `{key}` must be a path")),
                }
            }
        }
        // any other absolute path the command is given
        let mut other = Vec::new();
        absolute_strings(params, named, &mut other);
        for s in other {
            self.check(&s, access)?;
        }
        if !given && NEED_OUTPUT.contains(&id) {
            let key = named.first().copied().unwrap_or("path");
            return Err(root_err(format!("`{id}` writes to a default place when `{key}` is left out: give `{key}` inside a write root")));
        }
        if !given && NEED_INPUT.contains(&id) {
            let key = named.first().copied().unwrap_or("path");
            return Err(root_err(format!("`{id}`: give `{key}` inside a read root")));
        }
        Ok(match id {
            "file.save" if !given => Some(Lookup::ProjectFile),
            "export.queue.start" | "export.queue.retry" => Some(Lookup::QueueOutputs),
            _ => None,
        })
    }

    /// Check a control-channel call (`ui_control`): the engine command it runs, or the files a UI
    /// method names (`ui.screenshot {path}` writes).
    pub fn check_control(&self, method: &str, params: &Value) -> Result<Option<Lookup>, String> {
        if ENGINE_METHODS.contains(&method) {
            let id = params.get("command").and_then(Value::as_str).unwrap_or_default();
            let inner = params.get("params").cloned().unwrap_or(Value::Null);
            return self.check_command(id, &inner);
        }
        let access = if method == "ui.screenshot" { Access::Write } else { Access::Read };
        let mut paths = Vec::new();
        absolute_strings(params, &[], &mut paths);
        if let Some(p) = params.get("path").and_then(Value::as_str) {
            paths.push(p.to_string());
        }
        for p in paths {
            self.check(&p, access)?;
        }
        Ok(None)
    }

    /// Check what a [`Lookup`] found: `project.inspect`'s or `export.queue.list`'s result.
    pub fn check_lookup(&self, lookup: Lookup, found: &Value) -> Result<(), String> {
        match lookup {
            Lookup::ProjectFile => match found.get("path").and_then(Value::as_str) {
                Some(p) => self.check(p, Access::Write).map(drop),
                None => Err(root_err("the project has no file yet: save it with `path` inside a write root".into())),
            },
            Lookup::QueueOutputs => {
                let items = found.get("items").or(Some(found)).and_then(Value::as_array).cloned().unwrap_or_default();
                for p in items.iter().filter_map(|it| it.get("path").and_then(Value::as_str)) {
                    self.check(p, Access::Write)?;
                }
                Ok(())
            }
        }
    }
}

/// Strings in `v` (recursively, except under the top-level `skip` keys) that are absolute paths,
/// `~` paths or `file:` URLs.
fn absolute_strings(v: &Value, skip: &[&str], out: &mut Vec<String>) {
    fn walk(v: &Value, out: &mut Vec<String>, depth: usize) {
        if depth > 64 {
            return;
        }
        match v {
            Value::String(s) => {
                let t = s.trim();
                let b = t.as_bytes();
                let drive = b.len() > 2 && b[1] == b':' && b[0].is_ascii_alphabetic() && (b[2] == b'\\' || b[2] == b'/');
                if t.starts_with('/') || t.starts_with('\\') || t.starts_with('~') || drive || t.to_ascii_lowercase().starts_with("file:") {
                    out.push(t.to_string());
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out, depth + 1)),
            Value::Object(o) => o.values().for_each(|x| walk(x, out, depth + 1)),
            _ => {}
        }
    }
    match v {
        Value::Object(o) => o.iter().filter(|(k, _)| !skip.contains(&k.as_str())).for_each(|(_, x)| walk(x, out, 0)),
        v => walk(v, out, 0),
    }
}

/// `p` with symbolic links resolved: its longest existing ancestor's real path plus the rest
/// (which doesn't exist yet, so can't be a link).
fn resolve(p: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut at = p;
    loop {
        if let Ok(real) = at.canonicalize() {
            return Some(rest.iter().rev().fold(real, |acc: PathBuf, c| acc.join(c)));
        }
        rest.push(at.file_name()?.to_os_string());
        at = at.parent()?;
    }
}

#[cfg(test)]
mod tests;
