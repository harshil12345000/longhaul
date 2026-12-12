import json,subprocess,sys,os,re
task,arm=sys.argv[1],sys.argv[2]
here=os.path.dirname(os.path.abspath(__file__)); os.environ['PYTHONUTF8']='1'
T=json.load(open(os.path.join(here,'tasks.json')))[task]
inst=json.load(open(os.path.join(here,'inst.json'),encoding='utf8'))[T['iid']]
name=f'{task}__{arm}__1'; wd=os.path.join(here,'work',name); res=os.path.join(here,'results',name)
py=os.path.join(wd,'.venv','Scripts','python.exe')
def sh(*a): return subprocess.run(a,cwd=wd,capture_output=True,text=True,encoding='utf8')
# reset tests to base, then apply hidden test patch
sh('git','checkout','-q','--','testing'); sh('git','clean','-fdq','testing')
r=sh('git','apply','--whitespace=nowarn','_t.patch') if os.path.exists(os.path.join(wd,'_t.patch')) else None
if r is None or r.returncode!=0:
    open(os.path.join(wd,'_t.patch'),'w',encoding='utf8',newline='\n').write(inst['test_patch'])
    sh('git','checkout','-q','--','testing'); r=sh('git','apply','--whitespace=nowarn','_t.patch')
files=sorted({x.split('::')[0] for x in json.loads(inst['FAIL_TO_PASS'])+json.loads(inst['PASS_TO_PASS'])})
def fails():
    o=sh(py,'-m','pytest','-q','-rf','-o','filterwarnings=ignore::DeprecationWarning',*files).stdout
    return {l.split(' - ')[0][7:].strip() for l in o.splitlines() if l.startswith('FAILED ')}
A=fails()
src=sh('git','diff','--','src').stdout
open(os.path.join(wd,'_src.patch'),'w',encoding='utf8',newline='\n').write(src)
sh('git','checkout','-q','--','src'); B=fails()
sh('git','apply','_src.patch')
f2p=set(json.loads(inst['FAIL_TO_PASS']))
new=sorted(A-B-f2p); f2p_failed=sorted(A&f2p)
g={'applied_ok':r.returncode==0,'f2p_failed':f2p_failed,'new_regressions':new,'baseline_failures':sorted(B),'with_fix_failures':sorted(A),'passed':r.returncode==0 and not f2p_failed and not new,'src_diff_lines':len(src.splitlines())}
json.dump(g,open(os.path.join(res,'grade2.json'),'w'),indent=1)
print(name,g['passed'],f2p_failed,new)
