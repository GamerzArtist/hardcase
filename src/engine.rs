//! Trusted local QA. A successful check requires a complete, in-order set
//! of validated observations from one freshly opened browser context.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, String>;
pub const BROKEN: &str = include_str!("../fixtures/Almanac.html");
pub const FIXED: &str = include_str!("../fixtures/Almanac-fixed.html");
pub fn sha(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
#[derive(Clone, Debug)]
pub enum Input {
    Example(bool),
    Own(PathBuf),
}
impl Input {
    pub fn load(&self) -> Result<String> {
        match self {
            Self::Example(fixed) => Ok(if *fixed { FIXED } else { BROKEN }.to_owned()),
            Self::Own(p) => {
                let m = p
                    .symlink_metadata()
                    .map_err(|_| "File not found. Open the file again.")?;
                if !m.is_file()
                    || m.len() > 2_097_152
                    || !matches!(
                        p.extension()
                            .and_then(|x| x.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .as_str(),
                        "html" | "htm"
                    )
                {
                    return Err("Choose a single local HTML file up to 2 MB.".into());
                }
                fs::read_to_string(p).map_err(|_| "Use a readable UTF-8 HTML file.".into())
            }
        }
    }
    pub fn name(&self) -> String {
        match self {
            Self::Example(true) => "Almanac · fixed".into(),
            Self::Example(false) => "Almanac".into(),
            Self::Own(p) => p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .take(80)
                .collect(),
        }
    }
    pub fn file(&self) -> String {
        match self {
            Self::Example(true) => "Almanac-fixed.html".into(),
            Self::Example(false) => "Almanac.html".into(),
            _ => self.name(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Button {
    pub label: String,
    pub box4: [f32; 4],
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    pub step: String,
    pub visible: bool,
    pub ms: u64,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_ms: Option<u64>,
}
impl Frame {
    fn region_valid(&self) -> bool {
        self.region.map_or(true, |[x, y, w, h]| {
            self.visible
                && [x, y, w, h].iter().all(|c| c.is_finite())
                && x >= 0.
                && y >= 0.
                && w > 0.
                && h > 0.
                && x + w <= 960.01
                && y + h <= 540.01
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub title: String,
    pub browser: String,
    pub source: String,
    pub frames: Vec<Frame>,
    pub choices: Vec<Button>,
    /// Exact controls pressed in order, including the last press in test mode.
    /// Older single-button reports stored only 'label' and 'choices'.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Button>,
    pub mode: String,
    pub label: String,
    pub expected: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub sample: Option<bool>,
}
impl Record {
    pub fn passed(&self) -> bool {
        self.mode == "test" && self.frames.len() >= 3 && self.frames[self.end()].visible
    }
    pub fn end(&self) -> usize {
        self.frames.len().saturating_sub(1)
    }
    pub fn final_click(&self) -> usize {
        self.frames.len().saturating_sub(2)
    }
    pub fn prefix(&self) -> Vec<String> {
        let n = if self.mode == "test" {
            self.actions.len().saturating_sub(1)
        } else {
            self.actions.len()
        };
        self.actions[..n].iter().map(|b| b.label.clone()).collect()
    }
    pub fn path_caption(&self) -> String {
        if self.actions.is_empty() {
            self.label.clone()
        } else {
            self.actions
                .iter()
                .map(|b| b.label.as_str())
                .collect::<Vec<_>>()
                .join(" → ")
        }
    }
    pub fn step_caption(&self, n: usize) -> &str {
        if n == 0 {
            "Open page"
        } else if n == self.end() {
            "Reload"
        } else {
            self.actions
                .get(n - 1)
                .map(|b| b.label.as_str())
                .unwrap_or(&self.label)
        }
    }
    pub fn check(&self) -> Result<()> {
        if self.label.chars().count() > 52
            || self.expected.chars().count() > 72
            || self.source.len() != 64
            || !self.source.bytes().all(|x| x.is_ascii_hexdigit())
            || self.browser.is_empty()
            || self.choices.len() > 100
            || self.actions.len() > 4
            || self.choices.iter().chain(self.actions.iter()).any(|c| {
                c.label.is_empty()
                    || c.label.chars().count() > 52
                    || c.box4.iter().any(|v| !v.is_finite())
                    || c.box4[0] < 0.
                    || c.box4[1] < 0.
                    || c.box4[2] <= 0.
                    || c.box4[3] <= 0.
                    || c.box4[0] + c.box4[2] > 960.01
                    || c.box4[1] + c.box4[3] > 540.01
            })
        {
            return Err("Invalid check metadata.".into());
        }
        let mut order = vec!["Opened".to_owned()];
        if self.mode == "test" {
            for n in 1..self.actions.len() {
                order.push(format!("Step {n}"));
            }
            order.push("Clicked".to_owned());
            order.push("Reloaded".to_owned());
        }
        if self.frames.iter().any(|f| {
            !f.region_valid()
                || f.digest.len() != 64
                || !f.digest.bytes().all(|c| c.is_ascii_hexdigit())
        }) || self.frames.len() != order.len()
            || self.frames.iter().zip(order).any(|(f, s)| f.step != s)
            || self.frames.windows(2).any(|f| f[0].ms >= f[1].ms)
        {
            return Err("Missing or out-of-order evidence.".into());
        }
        match self.mode.as_str() {
            "preview"
                if self.frames.len() == 1
                    && self.actions.len() <= 3
                    && !self.frames[0].visible
                    && self.label.is_empty()
                    && self.expected.is_empty() =>
            {
                Ok(())
            }
            "test"
                if self.frames.len() == self.actions.len().max(1) + 2
                    && !self.expected.trim().is_empty()
                    && self.frames[..self.final_click()].iter().all(|f| !f.visible)
                    && self.frames[self.final_click()].visible
                    && self.actions.last().map_or(true, |a| {
                        a.label == self.label
                            && self
                                .choices
                                .iter()
                                .any(|b| b.label == a.label && b.box4 == a.box4)
                    })
                    && (self.actions.is_empty()
                        || (self.frames[self.final_click()].region.is_some()
                            && self.frames[self.end()]
                                .observed_ms
                                .is_some_and(|n| n >= 2000)))
                    && self
                        .choices
                        .iter()
                        .filter(|b| b.label == self.label)
                        .count()
                        == 1 =>
            {
                Ok(())
            }
            _ => Err("Incomplete capture. No verdict.".into()),
        }
    }
}
#[derive(Clone)]
pub struct Snapshot {
    pub rec: Record,
    pub images: Vec<egui::ColorImage>,
    pub dir: PathBuf,
}
pub enum Signal {
    Stage(String, Option<egui::ColorImage>),
    End(Result<Snapshot>),
}
fn image(path: &Path, expected: &str) -> Result<egui::ColorImage> {
    let buf = fs::read(path).map_err(|_| "Missing frame.")?;
    if sha(&buf) != expected {
        return Err("A frame has changed. Result hidden.".into());
    }
    let mut decoder = png::Decoder::new(buf.as_slice());
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| "Corrupt frame.")?;
    if (reader.info().width, reader.info().height) != (1440, 810) {
        return Err("Unexpected capture size.".into());
    }
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut pixels)
        .map_err(|_| "Unreadable frame.")?;
    let size = [info.width as usize, info.height as usize];
    match info.color_type {
        png::ColorType::Rgb => Ok(egui::ColorImage::from_rgb(size, &pixels)),
        png::ColorType::Rgba => Ok(egui::ColorImage::from_rgba_unmultiplied(size, &pixels)),
        _ => Err("Unsupported frame format.".into()),
    }
}
fn load(dir: PathBuf, rec: Record) -> Result<Snapshot> {
    rec.check()?;
    let images = rec
        .frames
        .iter()
        .enumerate()
        .map(|(i, f)| image(&dir.join(format!("{i}.png")), &f.digest))
        .collect::<Result<Vec<_>>>()?;
    Ok(Snapshot { rec, images, dir })
}
pub fn restore(dir: &Path) -> Result<Snapshot> {
    let bytes = fs::read(dir.join("receipt.json")).map_err(|_| "Saved result not found.")?;
    if bytes.len() > 65536
        || sha(&bytes) != fs::read_to_string(dir.join("sha256")).unwrap_or_default()
    {
        return Err("Receipt changed. Result hidden.".into());
    }
    let rec: Record = serde_json::from_slice(&bytes).map_err(|_| "Invalid receipt.")?;
    if rec.mode != "test" {
        return Err("Not a saved test.".into());
    }
    load(dir.to_owned(), rec)
}
pub fn history(home: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(home)
        .into_iter()
        .flatten()
        .filter_map(|f| f.ok())
        .filter(|f| {
            f.file_type().map_or(false, |t| t.is_dir())
                && f.file_name().to_string_lossy().starts_with("run-")
                && f.path().join("sha256").is_file()
        })
        .map(|f| f.path())
        .collect();
    paths.sort();
    paths.reverse();
    // Keep all paths; only one page of verified receipts is decoded by the UI.
    paths
}
fn commit(dir: &Path, rec: &Record) -> Result<()> {
    let contents = serde_json::to_vec_pretty(rec).map_err(|e| e.to_string())?;
    let write = |k: &str, b: &[u8]| -> Result<()> {
        let mut f = fs::File::create_new(dir.join(k)).map_err(|_| "Cannot create the receipt.")?;
        f.write_all(b)
            .and_then(|_| f.sync_all())
            .map_err(|_| "Cannot save the receipt.".into())
    };
    write("receipt.json", &contents)?;
    write("sha256", sha(&contents).as_bytes())
}
#[cfg(test)]
fn do_job(
    home: &Path,
    source: &Input,
    action: Option<(String, String, Option<String>)>,
    tx: &Sender<Signal>,
    cancel: &AtomicBool,
) -> Result<Snapshot> {
    do_path(home, source, action, &[], None, tx, cancel)
}
fn do_path(
    home: &Path,
    source: &Input,
    action: Option<(String, String, Option<String>)>,
    prefix: &[String],
    pinned: Option<&str>,
    tx: &Sender<Signal>,
    cancel: &AtomicBool,
) -> Result<Snapshot> {
    if prefix.len() > 3
        || prefix
            .iter()
            .any(|b| b.trim().is_empty() || b.chars().count() > 52)
    {
        return Err("Choose up to four actions.".into());
    }
    if !prefix.is_empty() && !matches!(source, Input::Own(_)) {
        return Err("Use a trusted local page to build a path.".into());
    }
    let html = source.load()?;
    let digest = sha(html.as_bytes());
    let test = action.is_some();
    let (label, expected, preview_source) = action.unwrap_or_default();
    if preview_source.is_some_and(|s| s != digest) || pinned.is_some_and(|s| s != digest) {
        return Err("File changed. Reopen it to check the new preview.".into());
    }
    let mode = if test { "test" } else { "preview" };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Check system time.")?
        .as_nanos();
    let dir = home.join(format!("{}-{}", if test { "run" } else { "pick" }, now));
    if !home.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(home)
            .map_err(|_| "Cannot create local storage.")?;
    }
    let meta = home.symlink_metadata().map_err(|_| "Missing workspace.")?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err("Use a private folder for local test history (0700).".into());
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|_| "Cannot create run folder.")?;
    let browser = if cfg!(test) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tools/chromium")
    } else {
        std::env::current_exe()
            .map_err(|_| "Cannot find application.")?
            .parent()
            .unwrap()
            .join(".tools/chromium")
    };
    let payload = serde_json::json!({"mode":mode,"prefix":prefix,"html":html,"label":label,"expected":expected,"browser":browser});
    struct Incomplete(PathBuf);
    impl Drop for Incomplete {
        fn drop(&mut self) {
            if self.0.as_os_str().is_empty() {
                return;
            }
            for name in [
                "0.png",
                "1.png",
                "2.png",
                "3.png",
                "4.png",
                "5.png",
                "receipt.json",
                "sha256",
            ] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
    let mut draft = Incomplete(dir.clone());
    let mut child = Command::new("python3")
        .args(["-I", "-B", "-c", include_str!("../runner.py")])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install Python 3 and Playwright.")?;
    let writer = child.stdin.take().unwrap();
    if serde_json::to_writer(writer, &payload).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not start check.".into());
    }
    let stdout = child.stdout.take().unwrap();
    let events = tx.clone();
    let capture_dir = dir.clone();
    let reader = std::thread::spawn(move || {
        let mut result = Err("Run ended without a complete receipt.".to_string());
        for line in BufReader::new(stdout).lines().map_while(|v| v.ok()) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if let Some(s) = v.get("stage").and_then(|s| s.as_str()) {
                // Only expose provisional pixels after checking the declared PNG.
                // No stage event by itself can save a result or create a verdict.
                let Some(n) = v.get("index").and_then(|i| i.as_u64()).filter(|&n| n < 6) else {
                    continue;
                };
                let frame = v
                    .get("digest")
                    .and_then(|t| t.as_str())
                    .and_then(|hash| image(&capture_dir.join(format!("{n}.png")), hash).ok());
                let _ = events.send(Signal::Stage(s.into(), frame));
            }
            if let Some(s) = v.get("error").and_then(|s| s.as_str()) {
                result = Err(s.into())
            }
            if let Some(rec) = v.get("done") {
                result = serde_json::from_value::<Record>(rec.clone())
                    .map_err(|_| "Unexpected browser receipt.".into())
            }
        }

        result
    });
    let began = std::time::Instant::now();
    let status = loop {
        if cancel.load(Ordering::Relaxed) || began.elapsed() > std::time::Duration::from_secs(35) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(if cancel.load(Ordering::Relaxed) {
                "Check stopped. No verdict."
            } else {
                "Timed out after 35 seconds. No verdict."
            }
            .into());
        }
        if let Some(exit) = child.try_wait().map_err(|_| "Cannot read browser state.")? {
            break exit;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    let result = reader
        .join()
        .map_err(|_| "Browser interrupted. No verdict.")?;
    if !status.success() {
        return Err("Browser interrupted. No verdict.".into());
    }
    let mut rec = result?;
    if rec.source != digest
        || rec.mode != mode
        || rec.label != label
        || rec.expected != expected
        || rec.actions.len() != prefix.len() + usize::from(test)
        || rec.prefix() != prefix
    {
        return Err("Mismatched browser receipt.".into());
    }
    rec.file = source.file();
    rec.sample = match source {
        Input::Example(fixed) => Some(*fixed),
        _ => None,
    };
    let snap = load(dir.clone(), rec)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Check stopped. No verdict.".into());
    }
    if test {
        commit(&dir, &snap.rec)?;
        draft.0.clear()
    }
    Ok(snap)
}
pub struct Handle {
    pub rx: Receiver<Signal>,
    pub cancel: Arc<AtomicBool>,
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}
pub fn start(
    home: PathBuf,
    input: Input,
    action: Option<(String, String, Option<String>)>,
    prefix: Vec<String>,
    pinned: Option<String>,
) -> Handle {
    let (tx, rx) = mpsc::channel();
    let flag = Arc::new(AtomicBool::new(false));
    let cancel = flag.clone();
    std::thread::spawn(move || {
        let res = do_path(
            &home,
            &input,
            action,
            &prefix,
            pinned.as_deref(),
            &tx,
            &flag,
        );
        let _ = tx.send(Signal::End(res));
    });
    Handle { rx, cancel }
}
pub fn pick() -> Result<Option<Input>> {
    let dialog="import tkinter as t\nfrom tkinter import filedialog\nw=t.Tk();w.withdraw();print(filedialog.askopenfilename(title='Open one trusted, self-contained HTML file',filetypes=[('Local HTML','*.html *.htm')]))";
    let p = Command::new("python3")
        .args(["-I", "-c", dialog])
        .output()
        .map_err(|_| "Cannot open file picker.")?;
    if !p.status.success() {
        return Err("Install Python Tk or launch with --open FILE.html.".into());
    }
    let s = String::from_utf8_lossy(&p.stdout);
    Ok((!s.trim().is_empty()).then(|| Input::Own(PathBuf::from(s.trim()))))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::process;
    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "hardcase-test-{}-{}",
            process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&d).unwrap();
        d
    }
    fn run(d: &Path, html: &str, expected: &str, source: Option<String>) -> Result<Snapshot> {
        let file = d.join("note.html");
        fs::write(&file, html).unwrap();
        do_job(
            d,
            &Input::Own(file),
            Some(("Add note".into(), expected.into(), source)),
            &mpsc::channel().0,
            &AtomicBool::new(false),
        )
    }
    fn no_result(d: &Path, html: &str, expected: &str, source: Option<String>, reason: &str) {
        let msg = run(d, html, expected, source)
            .err()
            .expect("A verdict was produced unexpectedly");
        assert!(msg.contains(reason), "{msg}");
        assert_eq!(history(d).len(), 0);
        assert!(fs::read_dir(d)
            .unwrap()
            .flatten()
            .all(|f| f.path().ends_with("note.html")));
    }
    const PAGE: &str = "<button onclick='this.textContent=\"Added\"'>Add note</button>";
    #[test]
    fn stale_input_is_rejected_before_run() {
        no_result(
            &temp(),
            PAGE,
            "Added",
            Some(sha(b"previous")),
            "File changed",
        );
    }
    #[test]
    fn preexisting_label_is_not_a_pass() {
        no_result(
            &temp(),
            &format!("{PAGE}<h1>Added</h1>"),
            "Added",
            None,
            "already visible",
        );
    }
    #[test]
    fn wrong_label_is_not_a_failure() {
        no_result(&temp(), PAGE, "Published", None, "did not appear");
    }
    #[test]
    fn ambiguous_button_is_not_clicked() {
        no_result(&temp(), &PAGE.repeat(2), "Added", None, "button changed");
    }
    #[test]
    fn bad_input_is_refused() {
        let d = temp();
        let f = d.join("test.html");
        fs::write(&f, [255]).unwrap();
        assert!(Input::Own(f.clone()).load().is_err());
        fs::write(&f, vec![b'a'; 2_097_153]).unwrap();
        assert!(Input::Own(f.clone()).load().is_err());
        let link = d.join("link.html");
        std::os::unix::fs::symlink(f, &link).unwrap();
        assert!(Input::Own(link).load().is_err());
        assert!(Input::Own(d).load().is_err());
    }
    #[test]
    fn async_restore_is_not_marked_missing() {
        let d = temp();
        let html = r#"<button onclick="localStorage.done='Yes';this.textContent='Added'">Add note</button><script>if (localStorage.done) setTimeout(()=>document.querySelector('button').textContent='Added',850)</script>"#;
        let snap = run(&d, html, "Added", None).unwrap();
        assert!(snap.rec.passed(), "An 850ms restore must survive a reload");
        assert!(snap.rec.frames[2].observed_ms.unwrap() >= 2000);
        assert!(snap.rec.frames[2].region.is_some());
    }
    #[test]
    fn transient_restore_is_checked_at_the_same_time() {
        let d = temp();
        let html = r#"<button onclick="localStorage.intent='yes';this.textContent='Added'">Add note</button><script>if (localStorage.intent){let n=document.querySelector('button');n.textContent='Added';setTimeout(()=>n.textContent='Add note',1300)}</script>"#;
        let snap = run(&d, html, "Added", None).unwrap();
        assert!(
            !snap.rec.passed(),
            "A provisional label is not a settled save"
        );
        assert!(snap.rec.frames[2].observed_ms.unwrap() >= 2000);
    }
    #[test]
    fn the_sixth_receipt_is_not_hidden_by_the_engine() {
        let d = temp();
        for idx in 0..6 {
            let item = d.join(format!("run-{idx}"));
            fs::DirBuilder::new().mode(0o700).create(&item).unwrap();
            fs::write(item.join("sha256"), b"x").unwrap();
        }
        assert_eq!(history(&d).len(), 6);
    }
    #[test]
    fn corrupted_evidence_is_rejected() {
        let d = temp();
        let snap = run(&d, PAGE, "Added", Some(sha(PAGE.as_bytes()))).unwrap();
        assert_eq!(history(&d), vec![snap.dir.clone()]);
        assert!(!snap.rec.passed());
        let mut reversed = snap.rec.clone();
        reversed.frames.reverse();
        assert!(reversed.check().is_err());
        let mut missing = snap.rec.clone();
        missing.frames.pop();
        assert!(missing.check().is_err());
        let mut invalid_hash = snap.rec.clone();
        invalid_hash.frames[2].digest = "÷".repeat(32);
        assert!(invalid_hash.check().is_err());
        let receipt = snap.dir.join("receipt.json");
        let original = fs::read(&receipt).unwrap();
        fs::write(&receipt, b"{}").unwrap();
        assert!(restore(&snap.dir).is_err());
        fs::write(&receipt, original).unwrap();
        assert!(restore(&snap.dir).is_ok());
        fs::write(snap.dir.join("1.png"), b"bad image").unwrap();
        assert!(restore(&snap.dir).is_err());
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;
    #[test]
    fn only_a_seen_label_can_supply_the_lens() {
        let sample: Frame = serde_json::from_str(
            r#"{"step":"Clicked","visible":true,"ms":2,"digest":"","region":[870,494,84,40]}"#,
        )
        .unwrap();
        assert_eq!(sample.region, Some([870., 494., 84., 40.]));
        let mut bad = sample.clone();
        bad.region = Some([900., 321., 96., 60.]);
        assert!(!bad.region_valid());
        bad.region = Some([0., 0., 10., 3.]);
        bad.visible = false;
        assert!(!bad.region_valid());
    }
    #[test]
    fn a_legacy_receipt_has_no_auto_focus() {
        let sample: Frame =
            serde_json::from_str(r#"{"step":"Clicked","visible":true,"ms":2,"digest":""}"#)
                .unwrap();
        assert_eq!(sample.region, None);
        assert!(sample.region_valid());
    }
}

#[cfg(test)]
mod guided_path {
    use super::*;
    fn run(
        home: &Path,
        doc: &str,
        names: &[&str],
        label: &str,
        expected: &str,
        pin: Option<&str>,
    ) -> Result<Snapshot> {
        let src = home.join("open.html");
        std::fs::write(&src, doc).unwrap();
        let steps = names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>();
        do_path(
            home,
            &Input::Own(src),
            (!expected.is_empty()).then(|| (label.into(), expected.into(), None)),
            &steps,
            pin,
            &mpsc::channel().0,
            &AtomicBool::new(false),
        )
    }
    fn unique(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!(
            "hardcase-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
        home
    }
    const BEFORE: &str = include_str!("../fixtures/harbor-pass/before.html");
    const AFTER: &str = include_str!("../fixtures/harbor-pass/after.html");
    const CHAIN: [&str; 2] = ["Choose sailing", "Reserve seat 4A"];
    #[test]
    fn verified_path_shows_a_real_revision() {
        let d = unique("revision");
        for (index, doc) in [BEFORE, AFTER].into_iter().enumerate() {
            let s = run(
                &d,
                doc,
                &CHAIN,
                "Save offline pass",
                "Pass stored",
                Some(&sha(doc.as_bytes())),
            )
            .unwrap();
            let rec = restore(&s.dir).unwrap().rec;
            assert_eq!(rec.passed(), index == 1);
            assert_eq!(rec.prefix(), CHAIN);
            assert_eq!(
                rec.path_caption(),
                "Choose sailing → Reserve seat 4A → Save offline pass"
            );
            assert_eq!(
                rec.frames.iter().map(|f| f.visible).collect::<Vec<_>>(),
                [false, false, false, true, index == 1]
            );
            assert_eq!(rec.step_caption(1), "Choose sailing");
            assert_eq!(rec.step_caption(3), "Save offline pass");
            assert_eq!(rec.step_caption(4), "Reload");
            let mut wrong = rec.clone();
            wrong.frames.remove(1);
            assert!(wrong.check().is_err());
            let mut wrong = rec.clone();
            wrong.actions.remove(0);
            assert!(wrong.check().is_err());
            let mut wrong = rec.clone();
            wrong.frames[1].visible = true;
            assert!(wrong.check().is_err());
            let mut wrong = rec.clone();
            wrong.actions[1].box4[0] = -1.;
            assert!(wrong.check().is_err());
            let mut wrong = rec.clone();
            wrong.frames[4].observed_ms = Some(3);
            assert!(wrong.check().is_err());
        }
        assert_eq!(history(&d).len(), 2);
    }
    #[test]
    fn draft_preview_and_bad_plans_never_issue_results() {
        let d = unique("draft");
        let sha = sha(BEFORE.as_bytes());
        let s = run(&d, BEFORE, &CHAIN, "", "", Some(&sha)).unwrap();
        assert_eq!(s.rec.actions.len(), 2);
        assert_eq!(s.rec.frames.len(), 1);
        assert!(!s.rec.passed());
        assert_eq!(s.rec.choices[0].label, "Save offline pass");
        for (doc, steps, label, expected, pin, reason) in [
            (
                AFTER,
                CHAIN.as_slice(),
                "",
                "",
                Some(sha.as_str()),
                "File changed",
            ),
            (
                BEFORE,
                &["A", "B", "C", "D"][..],
                "F",
                "Done",
                None,
                "up to four",
            ),
            (
                BEFORE,
                &["Choose sailing", "Missing"][..],
                "Save offline pass",
                "Pass stored",
                None,
                "button changed",
            ),
            (
                BEFORE,
                CHAIN.as_slice(),
                "Save offline pass",
                "One passenger",
                None,
                "already visible",
            ),
        ] {
            let err = run(&d, doc, steps, label, expected, pin)
                .err()
                .expect("Expected refusal");
            assert!(err.contains(reason), "{err}");
        }
        assert!(history(&d).is_empty());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
    }
}
