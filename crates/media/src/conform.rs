//! Interpret Footage ▸ Frame Rate: a source played at a rate other than its file's.
//!
//! [`ConformSource`] wraps a source so that its frame `n` sits at `n / assumed` seconds instead
//! of `n / file rate`: no frame is dropped or repeated, the media just runs faster or slower
//! (an overlay rendered at 24 fps played at 24.096 fps ends 0.4 % sooner). Its sound follows the
//! picture, so it is resampled by the same ratio and changes pitch with it, as a varispeed tape
//! does. The rest of FilmCraft sees an ordinary source whose [`MediaInfo`] reports the assumed
//! rate and the conformed duration, so clip lengths, trims and the renderer need no special case.

use std::sync::Arc;

use filmcraft_frame::{AudioBuffer, VideoFrame};
use filmcraft_time::{FrameRate, Tick};

use crate::{FrameRequest, MediaInfo, MediaKind, MediaSource, Result, SharedSource};

/// Slowest and fastest rate a file may be conformed to, relative to its own (1/100× to 100×).
const MAX_RATIO: i128 = 100;

/// Whether a source with `info` can play at `assumed` frames per second instead of its own rate:
/// a movie or image sequence with a picture, both rates positive and at most 100× apart.
pub fn can_conform(info: &MediaInfo, assumed: FrameRate) -> bool {
    let Some(v) = info.video.as_ref() else { return false };
    let file = v.frame_rate;
    if !matches!(info.kind, MediaKind::Movie | MediaKind::ImageSequence) || assumed.num <= 0 || assumed.den <= 0 || file.num <= 0 || file.den <= 0 {
        return false;
    }
    // assumed / file within [1/100, 100], compared without division
    let a = i128::from(assumed.num) * i128::from(file.den);
    let f = i128::from(file.num) * i128::from(assumed.den);
    a <= f * MAX_RATIO && f <= a * MAX_RATIO
}

/// `t` (in time at rate `from`) as the same frame position at rate `to`: `t × from / to`, rounded
/// to the nearest tick, saturating.
pub fn rescale(t: Tick, from: FrameRate, to: FrameRate) -> Tick {
    let num = i128::from(from.num) * i128::from(to.den);
    let den = i128::from(from.den) * i128::from(to.num);
    if num <= 0 || den <= 0 {
        return t;
    }
    // rates from a damaged project file can be huge: saturate instead of overflowing
    let Some(x) = i128::from(t.0).checked_mul(num) else {
        return Tick(if t.0 >= 0 { i64::MAX } else { i64::MIN });
    };
    let q = if x >= 0 { x.saturating_add(den / 2) / den } else { x.saturating_sub(den / 2) / den };
    Tick(i64::try_from(q).unwrap_or(if q > 0 { i64::MAX } else { i64::MIN }))
}

/// A media file's duration when it plays at `assumed` instead of `file` frames per second.
pub fn conformed_duration(duration: Tick, file: FrameRate, assumed: FrameRate) -> Tick {
    rescale(duration, file, assumed)
}

/// A source that plays `inner` at `assumed` frames per second (see the module docs).
pub struct ConformSource {
    inner: SharedSource,
    info: MediaInfo,
    file: FrameRate,
    assumed: FrameRate,
}

impl ConformSource {
    /// `inner` played at `assumed`; `inner` itself when it can't be ([`can_conform`]) or already
    /// plays at that rate.
    pub fn wrap(inner: SharedSource, assumed: FrameRate) -> SharedSource {
        let info = inner.info();
        let Some(file) = info.video.as_ref().map(|v| v.frame_rate) else { return inner };
        if !can_conform(info, assumed) || FrameRate::new(file.num, file.den) == FrameRate::new(assumed.num, assumed.den) {
            return inner;
        }
        let mut info = info.clone();
        info.duration = conformed_duration(info.duration, file, assumed);
        if let Some(v) = info.video.as_mut() {
            v.frame_rate = assumed;
        }
        Arc::new(Self { inner, info, file, assumed })
    }

    /// The file time showing the frame that interpreted time `t` shows: the same frame index,
    /// and the same fraction into it.
    fn file_time(&self, t: Tick) -> Tick {
        let frame = self.assumed.frame_at(t);
        let into = t.0.saturating_sub(self.assumed.tick_of(frame).0);
        // rounding must not carry the time into the file's next frame
        let into = rescale(Tick(into), self.assumed, self.file).0.clamp(0, (self.file.frame_duration().0 - 1).max(0));
        Tick(self.file.tick_of(frame).0.saturating_add(into))
    }

    /// The sample rate to read the file at so that its samples line up with interpreted time
    /// sampled at `sample_rate`: `sample_rate × file / assumed`, at least 1 Hz.
    fn file_sample_rate(&self, sample_rate: u32) -> u32 {
        let num = (i128::from(self.file.num) * i128::from(self.assumed.den)).checked_mul(i128::from(sample_rate));
        let den = i128::from(self.file.den) * i128::from(self.assumed.num);
        match num {
            Some(num) if den > 0 => u32::try_from(num.saturating_add(den / 2) / den).unwrap_or(u32::MAX).max(1),
            _ => sample_rate,
        }
    }
}

impl MediaSource for ConformSource {
    fn info(&self) -> &MediaInfo {
        &self.info
    }
    fn video_frame(&self, req: FrameRequest) -> Result<Arc<VideoFrame>> {
        self.inner.video_frame(FrameRequest { time: self.file_time(req.time), scale: req.scale })
    }
    fn video_frame_unturned(&self, req: FrameRequest) -> Result<(Arc<VideoFrame>, u8)> {
        self.inner.video_frame_unturned(FrameRequest { time: self.file_time(req.time), scale: req.scale })
    }
    fn audio(&self, start: i64, frames: usize, sample_rate: u32) -> Result<AudioBuffer> {
        self.audio_stream(0, start, frames, sample_rate)
    }
    fn still_orientation(&self) -> image::metadata::Orientation {
        self.inner.still_orientation()
    }
    fn audio_stream(&self, stream: usize, start: i64, frames: usize, sample_rate: u32) -> Result<AudioBuffer> {
        // sample k at `sample_rate` in interpreted time is sample k at the file sample rate
        let mut out = self.inner.audio_stream(stream, start, frames, self.file_sample_rate(sample_rate))?;
        out.sample_rate = sample_rate;
        Ok(out)
    }
    // Camera raw Source Settings reach the file under the conformed rate (merge with upstream #1078).
    fn raw_info(&self) -> Option<crate::raw::RawInfo> {
        self.inner.raw_info()
    }
    fn with_raw_settings(&self, settings: &crate::raw::RawSettings) -> Option<SharedSource> {
        Some(Self::wrap(self.inner.with_raw_settings(settings)?, self.assumed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VideoStreamInfo;
    use filmcraft_time::TICKS_PER_SECOND;

    /// A 10 s, 24 fps movie whose frames carry their index as their width, and whose sound is a
    /// ramp of its own file-rate sample index.
    struct Counter(MediaInfo);
    impl MediaSource for Counter {
        fn info(&self) -> &MediaInfo {
            &self.0
        }
        fn video_frame(&self, req: FrameRequest) -> Result<Arc<VideoFrame>> {
            let n = FrameRate::FPS_24.frame_at(req.time).max(0) as u32;
            Ok(Arc::new(VideoFrame::rgba8(n + 1, 1, vec![0; (n as usize + 1) * 4])))
        }
        fn audio(&self, start: i64, frames: usize, sample_rate: u32) -> Result<AudioBuffer> {
            Ok(AudioBuffer { sample_rate, channels: vec![(0..frames).map(|i| (start + i as i64) as f32 / sample_rate as f32).collect()] })
        }
    }

    fn movie() -> SharedSource {
        let video = VideoStreamInfo {
            width: 1,
            height: 1,
            frame_rate: FrameRate::FPS_24,
            par: (1, 1),
            codec: String::new(),
            pixel_format: String::new(),
            color: filmcraft_color::ColorInfo::SRGB_FULL,
            has_alpha: false,
            bitrate: None,
            hdr: None,
            color_assumed: None,
        };
        let info = MediaInfo {
            name: "counter".into(),
            kind: MediaKind::Movie,
            duration: Tick(10 * TICKS_PER_SECOND),
            video: Some(video),
            audio_streams: Vec::new(),
            container: String::new(),
            start_timecode: None,
            file_size: None,
        };
        Arc::new(Counter(info))
    }

    fn frame_at(src: &SharedSource, t: Tick) -> u32 {
        src.video_frame(FrameRequest::full(t)).map(|f| f.width - 1).unwrap_or(u32::MAX)
    }

    #[test]
    fn a_faster_rate_shows_every_frame_sooner_and_ends_sooner() {
        let assumed = FrameRate::from_f64(24.096);
        let src = ConformSource::wrap(movie(), assumed);
        assert_eq!(src.info().frame_rate(), assumed);
        assert!(src.info().duration < Tick(10 * TICKS_PER_SECOND), "{:?}", src.info().duration);
        // the same 240 frames, each at its start and just before the next one starts
        assert_eq!(src.info().frame_rate().frame_at(src.info().duration - Tick(assumed.frame_duration().0 / 2)), 239);
        for n in [0, 1, 23, 24, 100, 239] {
            assert_eq!(frame_at(&src, assumed.tick_of(n)), n as u32, "frame {n} starts at its conformed time");
            assert_eq!(frame_at(&src, assumed.tick_of(n + 1) - Tick(1)), n as u32, "frame {n} lasts until the next");
        }
        // at 24 fps, frame 240 would start at 10 s; at 24.096 the frame at 9.99 s is already #240
        assert_eq!(frame_at(&src, Tick(TICKS_PER_SECOND * 999 / 100)), FrameRate::FPS_24.frame_at(Tick(TICKS_PER_SECOND * 999 / 100)).max(0) as u32 + 1);
    }

    #[test]
    fn a_slower_rate_stretches_and_its_sound_follows() {
        let assumed = FrameRate::from_f64(12.0);
        let src = ConformSource::wrap(movie(), assumed);
        assert!(src.info().duration > Tick(19 * TICKS_PER_SECOND));
        assert_eq!(frame_at(&src, Tick(TICKS_PER_SECOND)), 12, "1 s in shows the file's frame from 0.5 s");
        // the sample at 1 s interpreted time is the file's sample at 0.5 s
        let a = src.audio(48_000, 1, 48_000).map(|b| (b.sample_rate, b.channels[0][0])).unwrap_or_default();
        assert_eq!(a.0, 48_000, "the buffer is in the rate asked for");
        assert!((a.1 - 0.5).abs() < 1e-3, "{a:?}");
    }

    #[test]
    fn the_file_rate_stills_and_wild_rates_are_left_alone() {
        let inner = movie();
        assert!(Arc::ptr_eq(&ConformSource::wrap(inner.clone(), FrameRate::new(48, 2)), &inner), "the file's own rate needs no wrapper");
        for wild in [FrameRate { num: 0, den: 1 }, FrameRate { num: 24, den: 0 }, FrameRate { num: -24, den: 1 }, FrameRate { num: 100_000, den: 1 }] {
            let s = ConformSource::wrap(movie(), wild);
            assert_eq!(s.info().frame_rate(), FrameRate::FPS_24, "{wild:?} is refused");
            assert_eq!(frame_at(&s, Tick(TICKS_PER_SECOND)), 24);
        }
        // rates a damaged project could hold: no overflow, just a saturated or unchanged time
        let huge = FrameRate { num: i64::MAX, den: 1 };
        for t in [Tick(i64::MAX), Tick(i64::MIN), Tick(0), Tick(-1)] {
            let _ = rescale(t, huge, FrameRate { num: 1, den: i64::MAX });
            let _ = rescale(t, FrameRate { num: 1, den: i64::MAX }, huge);
            let _ = conformed_duration(t, huge, FrameRate::FPS_24);
        }
        let mut still = movie().info().clone();
        still.kind = MediaKind::Still;
        assert!(!can_conform(&still, FrameRate::FPS_30));
    }
}
