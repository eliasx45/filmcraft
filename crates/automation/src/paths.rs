//! Relative file paths in commands from agents.
//!
//! The engine stores a path as it is given. `file.import {"paths": ["media/a.mov"]}` from a script
//! run in `~/edit` imported the file, the export worked, and the saved project then held
//! `media/a.mov`, which the next `--project` run resolves somewhere else: every clip came back
//! missing. `filmcraft-cli import` already made its paths absolute; the CLI's `exec` / `run` and
//! the MCP server now do the same for every command, against the caller's working directory (in
//! bridge mode the app's own directory is not the agent's). A leading `~/` is the home folder.
//!
//! Only the keys that name files are touched: `path`, `paths`, `dir`, `destination`,
//! `executable` (strings, or lists of strings); `folder`, `from` and `to` for the commands where
//! they are folders (`media.search`, `media.autoRelink`). A mask's `path` is a list of points,
//! not text, and stays as it is.

use serde_json::Value;

const FILE_KEYS: &[&str] = &["path", "paths", "dir", "destination", "executable"];
const FOLDER_KEYS: &[(&str, &[&str])] = &[("media.search", &["folder"]), ("media.autoRelink", &["folder", "from", "to"])];

/// Make the file paths in `params` of command `id` absolute (see the module docs).
pub fn absolute_file_params(id: &str, params: &mut Value) {
    let Some(obj) = params.as_object_mut() else { return };
    let extra = FOLDER_KEYS.iter().find(|(cmd, _)| *cmd == id).map(|(_, keys)| *keys).unwrap_or(&[]);
    for key in FILE_KEYS.iter().chain(extra) {
        match obj.get_mut(*key) {
            Some(Value::String(s)) => absolutize(s),
            Some(Value::Array(list)) => {
                for v in list {
                    if let Value::String(s) = v {
                        absolutize(s);
                    }
                }
            }
            _ => {}
        }
    }
}

fn absolutize(s: &mut String) {
    if s.is_empty() || s.contains("://") {
        return;
    }
    let expanded = match s.strip_prefix("~/") {
        Some(rest) => match std::env::var_os("HOME") {
            Some(home) => std::path::Path::new(&home).join(rest),
            None => return,
        },
        None => std::path::PathBuf::from(s.as_str()),
    };
    if expanded.is_absolute() {
        if let Some(t) = expanded.to_str() {
            *s = t.to_string();
        }
        return;
    }
    if let Ok(abs) = std::path::absolute(&expanded)
        && let Some(t) = abs.to_str()
    {
        *s = t.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cwd() -> String {
        std::env::current_dir().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn relative_file_paths_become_absolute_against_the_working_directory() {
        let mut p = json!({"paths": ["media/a.mov", "/abs/b.wav"], "bin": 3});
        absolute_file_params("file.import", &mut p);
        assert_eq!(p["paths"][0], json!(format!("{}/media/a.mov", cwd())));
        assert_eq!(p["paths"][1], "/abs/b.wav");
        assert_eq!(p["bin"], 3);
        let mut p = json!({"path": "out/x.mp4", "format": "h264"});
        absolute_file_params("file.exportMedia", &mut p);
        assert!(p["path"].as_str().unwrap().starts_with('/') && p["path"].as_str().unwrap().ends_with("out/x.mp4"), "{p}");
    }

    #[test]
    fn keys_that_are_not_files_stay_as_they_are() {
        // an effects folder, a mask's vertex list, a URL, and `from`/`to` outside auto-relink
        let mut p = json!({"folder": "Video Transitions/Wipe"});
        absolute_file_params("effects.list", &mut p);
        assert_eq!(p["folder"], "Video Transitions/Wipe");
        let mut p = json!({"path": [[10, 20], [30, 40]], "shape": "bezier"});
        absolute_file_params("masks.add", &mut p);
        assert_eq!(p["path"], json!([[10, 20], [30, 40]]));
        let mut p = json!({"path": "https://example.com/a.mov", "from": "word", "to": "other"});
        absolute_file_params("transcript.select", &mut p);
        assert_eq!(p, json!({"path": "https://example.com/a.mov", "from": "word", "to": "other"}));
        let mut p = json!({"from": "old/media", "to": "new/media"});
        absolute_file_params("media.autoRelink", &mut p);
        assert!(p["from"].as_str().unwrap().starts_with('/') && p["to"].as_str().unwrap().ends_with("new/media"), "{p}");
    }

    #[test]
    fn a_home_relative_path_is_expanded() {
        let Some(home) = std::env::var_os("HOME") else { return };
        let mut p = json!({"path": "~/edit/a.fcproj"});
        absolute_file_params("file.saveAs", &mut p);
        assert_eq!(p["path"], json!(std::path::Path::new(&home).join("edit/a.fcproj").to_string_lossy()));
    }
}
