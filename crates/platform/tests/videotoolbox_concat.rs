//! VideoToolbox on files concatenated from two recordings (`ffmpeg -f concat -c copy`): the
//! second part switches to another SPS / PPS or another PPS (in band at each IDR), and decoding
//! must stay in hardware past the switch (no fallback, every picture from VideoToolbox), bit-exact
//! with the software decoder (so also in the second part's colour), also after seeking into
//! either part. Its own test binary, so the
//! process-wide hardware counters count this test only. Skips without ffmpeg or a hardware
//! decoder.
#![cfg(target_os = "macos")]

#[path = "it/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};

use common::*;
use filmcraft_codecs::VideoDecoder;
use filmcraft_codecs::hw::{NalStreamInfo, StreamInfo, hw_stats};
use filmcraft_platform::HybridDecoder;
use filmcraft_platform::videotoolbox::VtDecoder;

/// A 2 s H.264 Main clip, 640x360, with `extra` encoder arguments.
fn part(ff: &Path, name: &str, extra: &[&str]) -> Option<PathBuf> {
    let mut args = vec!["-f", "lavfi", "-i", "testsrc2=s=640x360:r=24:d=2", "-c:v", "libx264", "-profile:v", "main", "-pix_fmt", "yuv420p"];
    args.extend_from_slice(extra);
    args.extend(["-x264-params", "bframes=2:keyint=12:min-keyint=12:scenecut=0"]);
    fixture(ff, name, &args)
}

/// `a` then `b`, joined without re-encoding.
fn concatenated(ff: &Path, name: &str, a: &Path, b: &Path) -> Option<PathBuf> {
    let list = dir().join(format!("{name}.txt"));
    std::fs::write(&list, format!("file '{}'\nfile '{}'\n", a.display(), b.display())).ok()?;
    let list = list.to_str()?.to_owned();
    fixture(ff, name, &["-f", "concat", "-safe", "0", "-i", &list, "-c", "copy"])
}

/// The second part differs in its SPS (VUI colour description: another output layout, so
/// VideoToolbox gets a new session) and PPS (initial QP), or in its PPS only (a format change the
/// session may take as it is).
#[test]
fn new_parameter_sets_at_an_idr_stay_in_hardware() {
    let ff = filmcraft_testkit::require_ffmpeg!();
    let Some(first) = part(&ff, "concat_part1.mp4", &["-crf", "23"]) else { return };
    let Some(colour) = part(&ff, "concat_part2_bt709.mp4", &["-crf", "30", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]) else {
        return;
    };
    let Some(qp) = part(&ff, "concat_part2_qp.mp4", &["-crf", "30"]) else { return };
    for (name, second) in [("concat_sps_pps.mp4", colour), ("concat_pps.mp4", qp)] {
        let Some(path) = concatenated(&ff, name, &first, &second) else { continue };
        if !check(name, &path) {
            return;
        }
    }
}

/// The checks for one concatenated file; false when there is no hardware decoder (skip).
fn check(name: &str, path: &Path) -> bool {
    let s = read_stream(path);
    let info = NalStreamInfo::from_entry(&s.entry).unwrap().unwrap();
    let Ok(vt) = VtDecoder::new(info.clone()) else {
        eprintln!("SKIPPED: no VideoToolbox hardware decoder for H.264");
        return false;
    };
    // the fixture really switches parameter sets, in band, at a sync sample of the second part
    let entry_info = StreamInfo::from(info.clone());
    let switch = s.samples.iter().position(|(x, _)| entry_info.parameters_changed(x)).expect("in-band parameter sets that differ from avcC's");
    assert!(s.sync[switch] && switch >= 24, "{name}: the switch is the second part's first IDR (sample {switch})");
    let reference = decode_all(filmcraft_codecs::software_video_decoder(&s.entry).unwrap().as_mut(), &s.samples);
    assert_eq!(reference.len(), s.samples.len(), "{name}");

    let before = hw_stats();
    let mut d = HybridDecoder::new(Box::new(vt), s.entry.clone(), info);
    let out = decode_all(&mut d, &s.samples);
    let after = hw_stats();
    assert!(d.is_hardware(), "{name}: still VideoToolbox after the switch");
    assert_eq!(after.fallbacks - before.fallbacks, 0, "{name}: no fallback to software");
    assert_eq!(after.frames - before.frames, out.len() as u64, "{name}: every picture decoded in hardware");
    assert_same(name, &out, &reference);

    // seeks: into the second part, back into the first, then the whole file again
    let syncs: Vec<usize> = (0..s.samples.len()).filter(|&i| s.sync[i]).collect();
    let mut sw = filmcraft_codecs::software_video_decoder(&s.entry).unwrap();
    for &k in syncs.iter().rev() {
        let end = (k + 17).min(s.samples.len());
        d.reset();
        sw.reset();
        assert_same(&format!("{name} from sample {k}"), &decode_all(&mut d, &s.samples[k..end]), &decode_all(sw.as_mut(), &s.samples[k..end]));
    }
    d.reset();
    assert_same(&format!("{name} after seeking around"), &decode_all(&mut d, &s.samples), &reference);
    assert!(d.is_hardware(), "{name}");
    assert_eq!(hw_stats().fallbacks - before.fallbacks, 0, "{name}: no fallback after seeks either");
    true
}
