# Hardcase Local · Guided Replay

**Did a change survive a reload?** Pick one to four buttons in a local HTML
page, name the new text you expect after the last click, and inspect the actual
browser frames before and after a reload. Edit the page yourself, rerun the same
path, and compare the two results.

This is the Linux x86-64 guided-replay component, not the entire Hardcase
platform. It is a native Rust application with a Python/Playwright worker.
It does not need an account or a model key.

## Build and run

Use a private, writable directory on Linux x86-64. Install Rust and Cargo
(tested with 1.100.1), a C compiler, X11 and Xcursor development files, Python
3.12 with venv, and Node/npm for browser preparation. A graphical session
(X11 or XWayland) is required for interactive use. Python Tk is optional for
the file picker; **Use file path** works without it.

From this directory in a shell, as an ordinary non-root user:

```sh
python3 -m venv .venv
. .venv/bin/activate
python3 -m pip install playwright==1.62.0
npm pack --ignore-scripts @sparticuz/chromium@158.0.1
python3 -I prepare_browser.py
cargo build --release --locked
cp target/release/hardcase-local ./Hardcase
./Hardcase
```

Keep the executable beside `.tools/`. The helper verifies both the npm tarball
and the extracted Chromium binary by SHA-256, and refuses to overwrite a browser.
Neither the browser nor a Rust toolchain ships in this source tree. The host
must support Chromium's sandbox. Local checks work offline once dependencies
are installed. On later launches, activate the same virtual environment and
run `./Hardcase`.

## Reproduce a regression

Start with **Try an example** for a one-click save, or try this four-step
case using the synthetic star catalogue included here.

1. In a fresh working directory inside the checkout, make a disposable copy:

   ```sh
   mkdir scratch
   cp fixtures/parallax/before.html scratch/Parallax.html
   ./Hardcase --open scratch/Parallax.html
   ```

2. Select **Northern sky → Brightest first → Open Atla 63 → Pin for tonight**
   on the preview. Use **Add step** after each of the first three selections.
   Enter `Atla 63 pinned` for the last one and choose **Run check**.
3. In **Reports**, compare the last click against reload. The label should
   appear, then disappear. **Compare** slides between the originals;
   **Evidence** shows the measured timestamps and source fingerprint.
4. In another shell from the checkout, replace **only the disposable copy**:

   ```sh
   cp fixtures/parallax/after.html scratch/Parallax.html
   ```

5. Choose **Test edit** in the same session. This time the same label should
   remain visible after reload. Reopen either saved report to compare it.
   The supplied second document is a manual edit, not an automated repair.

## Reproduce without a display

These commands use the bundled synthetic pages. Run one at a time, using new
output directories for each rehearsal. The recording command needs FFmpeg
with libx264.

```sh
cargo test --locked --release -- --test-threads=1
python3 -I path_tests.py
./Hardcase --check-ui ui-check
./Hardcase --record-local proof fixtures/parallax/before.html fixtures/parallax/after.html \
  Parallax.html "Northern sky" "Brightest first" "Open Atla 63" "Pin for tonight" "Atla 63 pinned"
```

The last command drives the native offscreen UI with scripted pointer and
text events. It stages a disposable copy, substitutes the supplied edit,
and reopens both reports. The MP4 records this native UI with a cursor
marker; the web page inside it is represented by six Chromium captures per
run, not continuous footage of the target. No physical desktop is implied.
Two Rust tests require separate synthetic histories and are ignored by
default: the render benchmark (`TEST_RECEIPTS`) and paging check
(`PAGING_RECEIPTS`, at least six receipts).

## What a result means

- Use only trusted, self-contained UTF-8 HTML you can safely replay (up to
  2 MiB). A fresh offline browser context is used for every preview and run.
  This is not a VM or an isolation boundary for untrusted code.
- The viewport is 960 × 540. Select visible, enabled, uniquely named buttons.
  The final expectation is a short, newly visible, exact DOM text match,
  not OCR. An unsupported path or an unstable sample is not a verdict.
- The page reloads once. The result describes the label at the measured
  sample around two seconds later. A missing label alone is **not** proof
  of permanent data loss or its cause.
- Keep `local-history/` and capture outputs private. They contain page
  screenshots, file names, labels, digests and timestamps. Checksums
  detect changes; they do not provide independent attestation.
- There is no public URL testing, arbitrary project import, phone control,
  cloud service, game simulation or 3D world in this component.

## Rights and notices

The first-party source, documentation and synthetic fixtures in this
guided-replay source tree are licensed under the [MIT License](LICENSE).
Third-party dependencies and bundled fonts retain their own licences.
Their notices are in [`notices/`](notices/) and [`assets/fonts/`](assets/fonts/).
