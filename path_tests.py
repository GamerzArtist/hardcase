"""Regression checks on the isolated, trusted Harbor Pass fixture."""
import json, subprocess, tempfile, pathlib, sys, hashlib
here=pathlib.Path(__file__).resolve().parent
before=(here/'fixtures/harbor-pass/before.html').read_text()
after=(here/'fixtures/harbor-pass/after.html').read_text()
assert hashlib.sha256(before.encode()).hexdigest().startswith('b8be535d')
assert hashlib.sha256(after.encode()).hexdigest().startswith('df0aa894')
chain=['Choose sailing','Reserve seat 4A','Save offline pass']

def observe(html, selected, text='', err=None):
    with tempfile.TemporaryDirectory() as d:
        plan=dict(prefix=selected[:-1] if text else selected,html=html,
                  mode='test' if text else 'preview',
                  browser=str(here/'.tools/chromium'),label=selected[-1] if text else '',expected=text)
        completed=subprocess.run([sys.executable,'-I','-B',str(here/'runner.py')],input=json.dumps(plan),cwd=d,text=True,capture_output=True,timeout=45,check=True)
        lines=[json.loads(line) for line in completed.stdout.splitlines()]
        final=lines[-1]
        if err:
            assert 'done' not in final and err in final.get('error',''), (err,final)
            print('NO VERDICT:',final['error'],flush=True)
            return
        assert 'done' in final, final
        rec=final['done']
        assert [a['label'] for a in rec.get('actions',[])]==selected, 'Missing or incorrect action sequence'
        for n,frame in enumerate(rec['frames']):
            assert hashlib.sha256((pathlib.Path(d)/f'{n}.png').read_bytes()).hexdigest()==frame['digest']
        return rec

if __name__=='__main__':
    for count in range(3):
        preview=observe(before,chain[:count])
        assert [choice['label'] for choice in preview['choices']]==[chain[count]], 'Preview did not show the chosen page'
        print('Next:',chain[count],flush=True)
    for html,passed in ((before,False),(after,True)):
        rec=observe(html,chain,'Pass stored')
        assert [f['visible'] for f in rec['frames']]==[False,False,False,True,passed]
        assert rec['frames'][-1]['observed_ms']>=2000
        print('Reload:',passed,flush=True)
    observe(before,chain,'One passenger','already visible')
    observe(before,['Choose sailing','Wrong seat','Save offline pass'],'Pass stored','button changed')
    observe(before,chain+['Another','One too many'],'Pass stored','four')
    observe('<button onclick="this.innerText=\'Next\'; document.querySelector(\'div\').innerHTML=\'<button>Next</button>\'">Start</button><div></div>', ['Start','Next'],'Complete','button changed')
    print('PASS: exact guided sequence, both outcomes and four refusals',flush=True)

