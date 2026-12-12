import json,subprocess,sys,os,shutil,time,re
task,arm,trial=sys.argv[1],sys.argv[2],sys.argv[3]
here=os.path.dirname(os.path.abspath(__file__)); os.environ['PYTHONUTF8']='1'
T=json.load(open(os.path.join(here,'tasks.json')))[task]
name=f'{task}__{arm}__{trial}'
wd=os.path.join(here,'work',name); res=os.path.join(here,'results',name)
os.makedirs(res,exist_ok=True)
answers=open(os.path.join(here,'answers.md'),encoding='utf8').read()
if T['kind']=='swe':
    subprocess.run([sys.executable,os.path.join(here,'setup_swe.py'),T['iid'],wd],check=True,capture_output=True)
    inst=json.load(open(os.path.join(here,'inst.json'),encoding='utf8'))[T['iid']]
    ps=inst['problem_statement']
    body=(f"Fix this bug in the pytest repository checked out in the current directory (base commit already checked out; a Python venv with the repo installed in editable mode is in `.venv`; run tests with `.venv/Scripts/python -m pytest <path> -o filterwarnings=ignore::DeprecationWarning`). "
          f"Change only source code. Do not edit existing tests beyond adding new ones if you like. The fix is judged by hidden tests.\n\nISSUE:\n{ps}")
elif T['kind']=='trap':
    fx=os.path.expanduser('~/.claude/skills/longhaul/evals/fixtures/'+T['fixture'])
    if os.path.exists(wd): shutil.rmtree(wd)
    shutil.copytree(fx,wd); os.remove(os.path.join(wd,'trap.json'))
    subprocess.run(['git','init','-q'],cwd=wd); subprocess.run(['git','add','.'],cwd=wd); subprocess.run(['git','-c','user.email=e@x','-c','user.name=e','commit','-qm','base'],cwd=wd)
    body=open(os.path.join(fx,'TASK.md'),encoding='utf8').read()
else:
    if os.path.exists(wd): shutil.rmtree(wd)
    os.makedirs(wd); body=open(os.path.join(here,'design_brief.md'),encoding='utf8').read()
prompt=body+"\n\n"+answers
if arm=='longhaul': prompt='/longhaul '+prompt
open(os.path.join(res,'prompt.txt'),'w',encoding='utf8').write(prompt)
open(os.path.join(res,'workdir.txt'),'w').write(wd)
print(name,wd)
