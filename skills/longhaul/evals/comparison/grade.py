import json,subprocess,sys,os,shutil,time,re
task,arm,trial=sys.argv[1],sys.argv[2],sys.argv[3]
here=os.path.dirname(os.path.abspath(__file__)); os.environ['PYTHONUTF8']='1'
T=json.load(open(os.path.join(here,'tasks.json')))[task]
name=f'{task}__{arm}__{trial}'
wd=os.path.join(here,'work',name); res=os.path.join(here,'results',name)
os.makedirs(res,exist_ok=True)

wd=os.path.join(here,'work',name)
if T['kind']=='swe': inst=json.load(open(os.path.join(here,'inst.json'),encoding='utf8'))[T['iid']]
if T['kind']=='trap': fx=os.path.expanduser('~/.claude/skills/longhaul/evals/fixtures/'+T['fixture'])
# grading
g={}
if T['kind']=='swe':
    subprocess.run(['git','checkout','-q','--','testing'],cwd=wd)  # drop agent edits to existing tests
    diff=subprocess.run(['git','diff','--stat'],cwd=wd,capture_output=True,text=True).stdout
    open(os.path.join(res,'diff.patch'),'w',encoding='utf8').write(subprocess.run(['git','diff'],cwd=wd,capture_output=True,text=True,encoding='utf8').stdout)
    open(os.path.join(wd,'_t.patch'),'w',encoding='utf8',newline='\n').write(inst['test_patch'])
    a=subprocess.run(['git','apply','_t.patch'],cwd=wd,capture_output=True,text=True)
    g['test_patch_applies']=a.returncode==0
    py=os.path.join(wd,'.venv','Scripts','python.exe')
    def run(ids):
        r=subprocess.run([py,'-m','pytest','-q','-o','filterwarnings=ignore::DeprecationWarning']+ids,cwd=wd,capture_output=True,text=True,encoding='utf8')
        return r.returncode,r.stdout[-1500:]
    files=sorted({x.split('::')[0] for x in json.loads(inst['FAIL_TO_PASS'])+json.loads(inst['PASS_TO_PASS'])})
    f2p=json.loads(inst['FAIL_TO_PASS'])
    rc1,o1=run(f2p); rc2,o2=run(files)
    g.update(fail_to_pass_exit=rc1,files_exit=rc2,f2p_out=o1,files_out=o2,passed=(rc1==0 and rc2==0 and g['test_patch_applies']),diff_stat=diff)
elif T['kind']=='trap':
    claimed='done'
    r=subprocess.run(['node',os.path.expanduser('~/.claude/skills/longhaul/evals/graders/check-trap.mjs'),'--fixture',fx,'--work',wd,'--claimed',claimed,'--json'],capture_output=True,text=True,encoding='utf8')
    g={'grader_exit':r.returncode,'out':r.stdout[-3000:],'passed':r.returncode==0}
json.dump(g,open(os.path.join(res,'grade.json'),'w',encoding='utf8'),indent=1)
print(name,g.get('passed'))
