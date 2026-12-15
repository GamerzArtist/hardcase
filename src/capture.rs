//! Instrumented capture of the same native GUI and real embedded example.
//! Rehearsal modes only: clean history; use either built-in examples or an explicit local before/after pair.
use super::*;
use std::io::Write;
use std::process::{ChildStdin, Command, Stdio};

/// Private, opt-in rehearsal. Both source versions are supplied by the caller;
/// only the new staging copy is changed, never either source file.
pub struct Rehearsal {
    first: String,
    revised: String,
    base: String,
    prefix: Vec<String>,
    action: String,
    expected: String,
}
impl Rehearsal {
    pub fn read(args: &[std::ffi::OsString]) -> Result<Self, String> {
        let first = Input::Own(PathBuf::from(&args[0])).load()?;
        let revised = Input::Own(PathBuf::from(&args[1])).load()?;
        let base = args[2]
            .to_str()
            .ok_or("Use a UTF-8 .html file name.")?
            .to_owned();
        if !(5..=8).contains(&args.len()) {
            return Err("Supply one to four button names.".into());
        }
        let prefix = args[3..args.len() - 2]
            .iter()
            .map(|a| {
                a.to_str()
                    .ok_or("Use UTF-8 action names.".to_string())
                    .map(str::to_owned)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let action = args[args.len() - 2]
            .to_str()
            .ok_or("Use UTF-8 action names.")?
            .to_owned();
        let expected = args[args.len() - 1]
            .to_str()
            .ok_or("Use UTF-8 expected text.")?
            .to_owned();
        if !base.ends_with(".html")
            || base.len() > 78
            || base.starts_with('.')
            || !base
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " _-.".contains(c))
            || prefix
                .iter()
                .any(|a| a.trim().is_empty() || a.chars().count() > 52)
            || action.trim().is_empty()
            || action.chars().count() > 52
            || expected.trim().is_empty()
            || expected.chars().count() > 72
            || first == revised
        {
            return Err("Use two different trusted pages, a simple .html filename, action, and exact expected text.".to_string());
        }
        Ok(Self {
            first,
            revised,
            base,
            prefix,
            action,
            expected,
        })
    }
}

const RATE: f32 = 24.;
struct Recording {
    start: Instant,
    runtime: Runtime,
    pointer: Pos2,
    pipe: ChildStdin,
    written: u64,
    bytes: Vec<u8>,
}
impl Recording {
    fn frame(&mut self, events: Vec<Event>) -> Result<(), String> {
        self.runtime.frame(1360, 840, events, Modifiers::default());
        if !self.runtime.desk.error.is_empty() {
            return Err(self.runtime.desk.error.clone());
        }
        self.copy_picture();
        let due = (self.start.elapsed().as_secs_f32() * RATE).floor() as u64 + 1;
        self.flush_picture(due)
    }
    fn copy_picture(&mut self) {
        self.bytes.clear();
        for pixel in &self.runtime.cpu.buf {
            self.bytes.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
    }
    fn flush_picture(&mut self, due: u64) -> Result<(), String> {
        while self.written < due {
            self.pipe
                .write_all(&self.bytes)
                .map_err(|_| "Encoder interrupted.")?;
            self.written += 1;
        }
        if let Some(delta) =
            Duration::from_secs_f32(self.written as f32 / RATE).checked_sub(self.start.elapsed())
        {
            std::thread::sleep(delta)
        }
        Ok(())
    }
    fn hold(&mut self, s: f32) -> Result<(), String> {
        let start = Instant::now();
        while start.elapsed().as_secs_f32() < s {
            self.frame(vec![])?;
        }
        Ok(())
    }
    fn move_to(&mut self, target: Pos2, secs: f32) -> Result<(), String> {
        let from = self.pointer;
        let at = Instant::now();
        loop {
            let t = (at.elapsed().as_secs_f32() / secs).min(1.);
            self.pointer = from + (target - from) * (t * t * (3. - 2. * t));
            self.frame(vec![Event::PointerMoved(self.pointer)])?;
            if t >= 1. {
                return Ok(());
            }
        }
    }
    fn button(&mut self, id: &str) -> Result<(), String> {
        let rect = *self
            .runtime
            .desk
            .controls
            .get(id)
            .ok_or_else(|| format!("Missing control {id}."))?;
        self.move_to(rect.center(), 0.44)?;
        self.hold(0.10)?;
        // Send release *before* blocking on FFmpeg. A slow consumer must
        // never turn an ordinary short press into a held pointer in egui.
        // Preserve both genuine render frames, timed by the same wall clock.
        let pressed = Instant::now();
        self.runtime.frame(
            1360,
            840,
            vec![click_event(self.pointer, true)],
            Modifiers::default(),
        );
        if !self.runtime.desk.error.is_empty() {
            return Err(self.runtime.desk.error.clone());
        }
        self.copy_picture();
        if let Some(rest) = Duration::from_millis(62).checked_sub(pressed.elapsed()) {
            std::thread::sleep(rest);
        }
        let due = (self.start.elapsed().as_secs_f32() * RATE).floor() as u64 + 1;
        self.runtime.frame(
            1360,
            840,
            vec![click_event(self.pointer, false)],
            Modifiers::default(),
        );
        self.flush_picture(due)?;
        if !self.runtime.desk.error.is_empty() {
            return Err(self.runtime.desk.error.clone());
        }
        self.copy_picture();
        let due = (self.start.elapsed().as_secs_f32() * RATE).floor() as u64 + 1;
        self.flush_picture(due)?;
        self.frame(vec![])?;
        Ok(())
    }
    fn settle(&mut self) -> Result<(), String> {
        self.move_to(p(1014., 96.), 0.32)?;
        while self.runtime.desk.worker.is_some() {
            self.frame(vec![])?;
        }
        self.hold(0.67)
    }
    fn expect(&self, pass: bool) -> Result<(), String> {
        let album = self.runtime.desk.album.as_ref().ok_or("Missing report.")?;
        if self.runtime.desk.page != Page::Result || album.rec.passed() != pass {
            return Err("Unexpected result.".into());
        }
        engine::restore(&album.dir)?;
        Ok(())
    }
    fn type_entry(&mut self, text: &str) -> Result<(), String> {
        for letter in text.chars() {
            self.frame(vec![Event::Text(letter.to_string())])?;
            self.hold(0.032)?;
        }
        Ok(())
    }
    fn take(&mut self, dest: &Path, key: &str) -> Result<(), String> {
        self.runtime.cpu.save(&dest.join(format!("{key}.png")))?;
        eprintln!("{} · {:.2}s", key, self.start.elapsed().as_secs_f32());
        Ok(())
    }
    fn local_journey(&mut self, dest: &Path, local: &Rehearsal) -> Result<(), String> {
        self.frame(vec![Event::PointerMoved(self.pointer)])?;
        if self.runtime.desk.page != Page::Home || !self.runtime.desk.recent.is_empty() {
            return Err("Expected a cold launch.".into());
        }
        self.hold(1.15)?;
        self.take(dest, "01-launch")?;
        self.button("path_option")?;
        self.button("path_text")?;
        self.type_entry(&local.base)?;
        self.hold(0.32)?;
        self.take(dest, "02-source")?;
        self.button("load_file")?;
        self.settle()?;
        let a = self.runtime.desk.album.as_ref().ok_or("No preview.")?;
        if a.rec.sample.is_some()
            || a.rec.source != engine::sha(local.first.as_bytes())
            || a.rec.file != local.base
            || a.rec.mode != "preview"
        {
            return Err("Wrong preview target.".into());
        }
        // Rehearse precisely the ordinary buttons the caller named.
        // Each selected choice must be found on the current visible preview.
        for (i, label) in local
            .prefix
            .iter()
            .chain(std::iter::once(&local.action))
            .enumerate()
        {
            let next = self
                .runtime
                .desk
                .album
                .as_ref()
                .ok_or("Missing page preview.")?;
            if next.rec.prefix() != local.prefix[..i]
                || next.rec.source != engine::sha(local.first.as_bytes())
                || next.rec.mode != "preview"
            {
                return Err("Preview lost the selected button history.".into());
            }
            let idx = next
                .rec
                .choices
                .iter()
                .position(|b| b.label == *label)
                .ok_or_else(|| format!("No matching visible button for step {}.", i + 1))?;
            if i == 0 {
                self.take(dest, "03-buttons")?;
            }
            self.button(&format!("button{idx}"))?;
            if self.runtime.desk.selected != *label {
                return Err(format!("Button {} was not selected", i + 1));
            }
            self.move_to(p(1241., 407.), 0.30)?;
            if i < local.prefix.len() {
                self.hold(0.44)?;
                self.take(dest, &format!("03-step-{}", i + 1))?;
                self.button("append")?;
                self.settle()?;
                if !engine::history(&self.runtime.desk.home).is_empty() {
                    return Err("Preview created a verdict.".into());
                }
            }
        }
        self.button("entry")?;
        self.type_entry(&local.expected)?;
        self.hold(0.5)?;
        self.take(dest, "04-assertion")?;
        self.button("run")?;
        self.settle()?;
        self.expect(false)?;
        let original = self.runtime.desk.album.as_ref().unwrap().clone();
        if original.rec.source != engine::sha(local.first.as_bytes())
            || original.rec.prefix() != local.prefix
            || original.rec.actions.len() != local.prefix.len() + 1
            || original.rec.label != local.action
            || original.rec.expected != local.expected
            || original.rec.sample.is_some()
        {
            return Err("First receipt does not match.".into());
        }
        self.take(dest, "05-after-reload")?;
        self.hold(0.9)?;
        self.button("play")?;
        self.move_to(p(1130., 116.), 0.55)?;
        let mut filmed = std::collections::BTreeSet::new();
        while self.runtime.desk.play.is_some() {
            self.frame(vec![])?;
            let n = self.runtime.desk.frame;
            if !local.prefix.is_empty()
                && self.runtime.desk.step_at.elapsed().as_millis() > 300
                && filmed.insert(n)
            {
                self.take(dest, &format!("05-frame-{n}"))?;
            }
        }
        if self.runtime.desk.frame != original.rec.end() {
            return Err("Replay did not finish.".into());
        }
        self.hold(0.45)?;
        self.button("lens1")?;
        self.hold(0.35)?;
        self.button("zoom")?;
        self.hold(0.63)?;
        self.take(dest, "06-zoom")?;
        self.button("lens2")?;
        self.hold(0.62)?;
        self.button("zoom")?;
        self.button("tab1")?;
        let r = *self.runtime.desk.controls.get("wipe").ok_or("No wipe.")?;
        let start = self.runtime.desk.divider;
        self.move_to(p(r.left() + r.width() * start, r.center().y), 0.45)?;
        self.frame(vec![click_event(self.pointer, true)])?;
        self.move_to(p(r.left() + r.width() * 0.96, r.center().y), 0.72)?;
        if self.runtime.desk.divider < 0.9 {
            return Err("Wipe did not travel.".into());
        }
        self.hold(0.4)?;
        self.move_to(p(r.left() + r.width() * 0.36, r.center().y), 0.87)?;
        self.frame(vec![click_event(self.pointer, false)])?;
        self.hold(0.4)?;
        self.take(dest, "07-compare")?;
        self.button("tab2")?;
        self.hold(0.94)?;
        self.take(dest, "08-evidence")?;
        self.button("check_area")?;
        self.hold(0.55)?;
        if self.runtime.desk.page != Page::Choose
            || self.runtime.desk.expected != local.expected
            || self.runtime.desk.selected != local.action
        {
            return Err("Draft did not survive switch.".into());
        }
        self.take(dest, "09-preserved-draft")?;
        self.button("reports_area")?;
        if self.runtime.desk.view != View::Receipt || self.runtime.desk.frame != original.rec.end()
        {
            return Err("Report did not restore after switch.".into());
        }
        self.button("tab0")?;
        self.hold(0.36)?;
        // This one instant models a developer saving their own file. Do not
        // report that Hardcase fixed anything: this is an external revision.
        let edit = Path::new(&local.base);
        if Input::Own(edit.into()).load()? != local.first {
            return Err("Test copy changed before the edit.".into());
        }
        let tmp = Path::new("next-revision.html.tmp");
        let mut next = std::fs::File::create_new(tmp).map_err(|e| e.to_string())?;
        next.write_all(local.revised.as_bytes())
            .map_err(|e| e.to_string())?;
        drop(next);
        std::fs::rename(tmp, edit).map_err(|e| e.to_string())?;
        eprintln!(
            "External revision supplied at {:.2}s",
            self.start.elapsed().as_secs_f32()
        );
        self.move_to(p(1052., 171.), 0.4)?;
        self.hold(1.75)?;
        if !self.runtime.desk.file_changed {
            return Err("File change was not surfaced.".into());
        }
        self.take(dest, "10-external-edit")?;
        self.button("rerun")?;
        self.settle()?;
        self.expect(true)?;
        let updated = self.runtime.desk.album.as_ref().unwrap().clone();
        if updated.rec.source != engine::sha(local.revised.as_bytes())
            || updated.rec.file != local.base
            || updated.rec.prefix() != original.rec.prefix()
            || updated.rec.label != original.rec.label
            || updated.rec.expected != original.rec.expected
            || updated.rec.sample.is_some()
        {
            return Err("Corrected receipt does not match the action.".into());
        }
        self.take(dest, "11-new-result")?;
        self.hold(0.88)?;
        self.button("family0")?;
        self.hold(0.24)?;
        self.button("family0")?;
        self.button("saved1")?;
        self.settle()?;
        self.expect(false)?;
        if self.runtime.desk.album.as_ref().unwrap().dir != original.dir {
            return Err("Wrong earlier receipt.".into());
        }
        self.hold(0.5)?;
        self.take(dest, "12-reopened-original")?;
        self.button("saved0")?;
        self.settle()?;
        self.expect(true)?;
        if self.runtime.desk.album.as_ref().unwrap().dir != updated.dir {
            return Err("Wrong latest receipt.".into());
        }
        self.move_to(p(1128., 142.), 0.47)?;
        self.hold(1.11)?;
        self.take(dest, "13-reopened-fix")?;
        Ok(())
    }
    fn capture(&mut self) -> Result<(), String> {
        self.frame(vec![Event::PointerMoved(self.pointer)])?;
        self.hold(1.1)?;
        self.button("sample")?;
        self.settle()?;
        self.button("button0")?;
        self.hold(0.55)?;
        self.button("run")?;
        self.settle()?;
        self.expect(false)?;
        self.hold(0.85)?;
        self.button("play")?;
        self.move_to(p(1024., 98.), 0.75)?;
        while self.runtime.desk.play.is_some() {
            self.frame(vec![])?;
        }
        if self.runtime.desk.frame != 2 {
            return Err("Replay interrupted.".into());
        }
        self.hold(0.55)?;
        self.button("tab1")?;
        let r = *self
            .runtime
            .desk
            .controls
            .get("wipe")
            .ok_or("No comparison available.")?;
        self.move_to(r.center(), 0.45)?;
        self.frame(vec![click_event(self.pointer, true)])?;
        self.move_to(p(r.left() + r.width() * 0.85, r.center().y), 0.8)?;
        if self.runtime.desk.divider < 0.82 {
            return Err("Compare movement failed.".into());
        }
        self.hold(0.55)?;
        self.move_to(p(r.left() + r.width() * 0.50, r.center().y), 0.8)?;
        self.frame(vec![click_event(self.pointer, false)])?;
        self.hold(0.5)?;
        self.button("fixed")?;
        self.settle()?;
        self.expect(true)?;
        self.hold(1.35)?;
        Ok(())
    }
}
pub fn record(dest: &Path, local: Option<Rehearsal>) -> Result<(), String> {
    std::fs::create_dir(dest).map_err(|_| "Choose a new walkthrough folder.")?;
    let dest = dest.canonicalize().map_err(|e| e.to_string())?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgb24",
            "-video_size",
            "1360x840",
            "-framerate",
            "24",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-threads",
            "2",
            "-crf",
            "17",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(dest.join("Hardcase-Local-Native-Walkthrough.mp4"))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| "Install FFmpeg with libx264 to record an example.")?;
    let mut runtime = Runtime::new(dest.join("history"));
    runtime.show_pointer = true;
    let mut recording = Recording {
        start: Instant::now(),
        runtime,
        pointer: p(976., 660.),
        pipe: child.stdin.take().unwrap(),
        written: 0,
        bytes: Vec::with_capacity(1360 * 840 * 3),
    };
    let outcome = if let Some(local) = local {
        (|| {
            let working = dest.join("staging");
            std::fs::create_dir(&working).map_err(|e| e.to_string())?;
            let mut staged =
                std::fs::File::create_new(working.join(&local.base)).map_err(|e| e.to_string())?;
            staged
                .write_all(local.first.as_bytes())
                .map_err(|e| e.to_string())?;
            drop(staged);
            std::env::set_current_dir(&working).map_err(|e| e.to_string())?;
            recording.local_journey(&dest, &local)
        })()
    } else {
        recording.capture()
    };
    drop(recording);
    let ok = child.wait().map_err(|e| e.to_string())?.success();
    outcome?;
    if !ok {
        return Err("Encoder did not finish.".into());
    }
    Ok(())
}
