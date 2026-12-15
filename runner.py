"""Only trusted self-contained local HTML. Up to four explicitly selected buttons in a fresh, offline context."""
from pathlib import Path
import hashlib
import json
import sys
import time

ORIGIN = 'https://hardcase.invalid/'
CSP = ("default-src 'none'; style-src 'unsafe-inline'; img-src data:; script-src 'unsafe-inline'; "
       "font-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; "
       "object-src 'none'; connect-src 'none'")
VIEW = {'width': 960, 'height': 540}
CHROME = '78af8b346e62fd075f14f898754c867a217302095cac0efb5560f9307aff3121'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def check(condition, reason):
    if not condition:
        raise ValueError(reason)


def norm(text):
    return ' '.join(text.split())


def run(job, output):
    from playwright.sync_api import sync_playwright
    html = job['html'].encode()
    check(0 < len(html) <= 2097152, 'Use one HTML file up to 2 MB.')
    check(job['mode'] in ['preview', 'test'], 'Unsupported check.')
    prefix = job.get('prefix', [])
    check(isinstance(prefix, list) and len(prefix) <= 3 and
          all(isinstance(x, str) and x.strip() and len(x) <= 52 for x in prefix),
          'Choose up to four ordinary on-screen buttons.')
    if job['mode'] == 'test':
        check(isinstance(job.get('label'), str) and 0 < len(job['label'].strip()) <= 52, 'Choose a visible button.')
        check(isinstance(job.get('expected'), str) and job['expected'].strip() and len(job['expected']) <= 72,
              'Use a short, exact label.')
    else:
        check(not job.get('label') and not job.get('expected'), 'Preview cannot assert a result.')
    exe = Path(job['browser'])
    reason = 'Local Chromium is missing or changed. Run setup.'
    check(exe.is_file() and not exe.is_symlink() and exe.stat().st_size == 221207776, reason)
    with exe.open('rb') as f:
        check(hashlib.file_digest(f, 'sha256').hexdigest() == CHROME, reason)
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=str(exe), headless=True,
                                     chromium_sandbox=True, timeout=12000)
        ctx = browser.new_context(viewport=VIEW, device_scale_factor=1.5,
                                  accept_downloads=False, offline=True,
                                  service_workers='block', reduced_motion='reduce', permissions=[])
        page = ctx.new_page()
        page.set_default_timeout(4500)
        navs = 0

        def route(route):
            nonlocal navs
            r = route.request
            if (r.url == ORIGIN and r.method == 'GET' and r.is_navigation_request()
                    and r.frame == page.main_frame and not navs):
                navs += 1
                route.fulfill(body=html, content_type='text/html; charset=utf-8',
                              headers={'Content-Security-Policy': CSP, 'Cache-Control': 'no-store'})
            else:
                errors.append('Needs one self-contained page. Another resource was requested.')
                route.abort()

        ctx.route('**/*', route)
        ctx.on('page', lambda _: errors.append('Pop-ups are not supported.'))
        page.on('pageerror', lambda _: errors.append('The page reported a script error.'))
        page.on('dialog', lambda d: (errors.append('Unexpected dialog.'), d.dismiss()))
        page.on('console', lambda m: errors.append('The page reported an error or blocked request.')
                if m.type == 'error' else None)
        page.on('download', lambda _: errors.append('Downloads are not allowed.'))
        start = time.monotonic()
        page.goto(ORIGIN, wait_until='load')
        rec = {'title': norm(page.title())[:48] or 'Untitled', 'browser': browser.version,
               'source': sha(html), 'frames': [], 'actions': [], 'choices': [], 'mode': job['mode'],
               'label': job.get('label', ''), 'expected': job.get('expected', '')}

        def review():
            check(page.url == ORIGIN and navs == 1, 'The check left this page.')
            if errors:
                raise ValueError(errors[0])

        def inspect_label():
            if not rec['expected']:
                return None
            matches = page.get_by_text(rec['expected'], exact=True)
            for item in matches.all()[:32]:
                if not item.is_visible():
                    continue
                box = item.evaluate("""el => {
                    const r=el.getBoundingClientRect(), x=r.x+r.width/2, y=r.y+r.height/2;
                    if(!el.checkVisibility({opacityProperty:true,visibilityProperty:true}) ||
                        x<0 || y<0 || x>=innerWidth || y>=innerHeight ||
                        !el.contains(document.elementFromPoint(x,y))) return null;
                    const l=Math.max(0,r.left), t=Math.max(0,r.top);
                    return [l,t,Math.min(r.right,innerWidth)-l, Math.min(r.bottom,innerHeight)-t]
                }""")
                if box is not None:
                    return box
            return None

        def capture(step):
            # Treat slow restores as an observation problem, not data loss.
            # The receipt records the actual observation time for each frame.
            began = time.monotonic()
            page.evaluate('document.fonts.ready')
            if job['mode'] == 'preview':
                page.wait_for_timeout(190)
                region = None
            elif step.startswith('Step '):
                # The declared result must be new after the final button.
                # Never accept a label already visible at an earlier boundary.
                page.wait_for_timeout(300)
                region = inspect_label()
                check(region is None, 'That label is already visible before the last action.')
            else:
                last = None
                steady_since = began
                while True:
                    review()
                    region = inspect_label()
                    now = time.monotonic()
                    if region != last:
                        last, steady_since = region, now
                    if step != 'Reloaded' and region is not None and now - steady_since >= .14:
                        break
                    if now - began >= 2:
                        check(now - steady_since >= .14, 'Unstable label. No verdict.')
                        break
                    page.wait_for_timeout(70)
            review()
            observed = round((time.monotonic() - began)*1000)
            stamp = round((time.monotonic() - start)*1000)
            png = page.screenshot(type='png', animations='disabled', timeout=6000)
            review()
            check(region == inspect_label(), 'Label changed during capture. No verdict.')
            path = output / (str(len(rec['frames'])) + '.png')
            with path.open('xb') as f:
                f.write(png)
            rec['frames'].append({'step': step, 'visible': region is not None, 'region': region, 'observed_ms': observed, 'ms': stamp, 'digest': sha(png)})
            print(json.dumps({'stage': 'Inspect' if job['mode'] == 'preview' else step, 'digest': sha(png), 'index': len(rec['frames'])-1}), flush=True)

        def discover():
            review()
            buttons = []
            for node in page.locator('button,[role="button"]').all()[:100]:
                if not node.is_visible() or not node.is_enabled():
                    continue
                label = norm(node.inner_text())
                bounds = node.bounding_box()
                if not label or len(label) > 52 or not bounds:
                    continue
                locator = page.get_by_role('button', name=label, exact=True)
                if locator.count() != 1 or locator.bounding_box() != bounds:
                    continue
                x, y, w, h = [bounds[k] for k in ['x', 'y', 'width', 'height']]
                if (0 <= x < x+w <= 960 and 0 <= y < y+h <= 540 and node.evaluate("""el => {
                    const r = el.getBoundingClientRect();
                    return el.checkVisibility({opacityProperty:true,visibilityProperty:true}) &&
                      el.contains(document.elementFromPoint(r.x+r.width/2, r.y+r.height/2))
                }""")):
                    buttons.append({'label': label, 'box4': [x, y, w, h]})
            review()
            return buttons

        def press(label):
            choice = [b for b in rec['choices'] if b['label'] == label]
            check(len(choice) == 1, 'That button changed. Choose it again.')
            review()
            # Only the one uniquely named, visible in-frame control a person
            # selected, never a guessed next action or a supplied selector.
            actual = page.get_by_role('button', name=label, exact=True)
            check(actual.count() == 1, 'That button changed. Choose it again.')
            rect = actual.bounding_box()
            check(rect and [rect[k] for k in ['x','y','width','height']] == choice[0]['box4'],
                  'The button moved. Wait for a settled page.')
            actual.click(timeout=3500)
            page.mouse.move(0, 0)
            rec['actions'].append(choice[0])
            review()

        if job['mode'] == 'test':
            capture('Opened')
            check(not rec['frames'][0]['visible'], 'That label is already visible. Choose what changes.')
        elif prefix:
            page.evaluate('document.fonts.ready')
            page.wait_for_timeout(300)

        for index, label in enumerate(prefix):
            rec['choices'] = discover()
            press(label)
            if job['mode'] == 'test':
                capture(f'Step {index + 1}')
            else:
                page.wait_for_timeout(300)

        if job['mode'] == 'preview':
            capture('Opened')
            rec['choices'] = discover()
        else:
            rec['choices'] = discover()
            check(inspect_label() is None, 'That label is already visible before the last action.')
            press(rec['label'])
            capture('Clicked')
            check(rec['frames'][-1]['visible'], 'The label did not appear within 2s. Check the wording.')
            navs = 0
            page.reload(wait_until='load')
            capture('Reloaded')
        review()
        ctx.close()
        browser.close()
        return rec


if __name__ == '__main__':
    try:
        print(json.dumps({'done': run(json.load(sys.stdin), Path.cwd())}))
    except ValueError as error:
        print(json.dumps({'error': str(error)}))
    except ImportError:
        print(json.dumps({'error': 'Install Python Playwright before running a check.'}))
    except Exception as error:
        print(json.dumps({'error': 'Local capture interrupted (' + type(error).__name__ + '). No verdict.'}))



