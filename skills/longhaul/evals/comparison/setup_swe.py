import json,subprocess,sys,os,shutil
iid,dest=sys.argv[1],sys.argv[2]
inst=json.load(open('inst.json',encoding='utf8'))[iid]
here=os.path.dirname(os.path.abspath(__file__))
if os.path.exists(dest): shutil.rmtree(dest,ignore_errors=True)
def run(*a,**k): return subprocess.run(a,check=True,**k)
run('git','clone','-q',os.path.join(here,'pytest.git'),dest)
run('git','-C',dest,'checkout','-q',inst['base_commit'])
run('git','-C',dest,'config','user.email','eval@example.com'); run('git','-C',dest,'config','user.name','eval')
run(sys.executable,'-m','venv',os.path.join(dest,'.venv'))
py=os.path.join(dest,'.venv','Scripts','python.exe')
run(py,'-m','pip','install','-q','-e',dest,'hypothesis','xmlschema','pexpect','attrs','argcomplete','pygments','mock','nose','requests')
open(os.path.join(dest,'.git','info','exclude'),'a').write('\n.venv\n')
