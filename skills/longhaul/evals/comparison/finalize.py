import sys,os,glob
here=os.path.dirname(os.path.abspath(__file__))
for d in glob.glob(os.path.join(here,'results','*__1')):
    p=os.path.join(d,'prompt.txt'); w=os.path.join(d,'workdir.txt')
    if not (os.path.exists(p) and os.path.exists(w)): continue
    s=open(p,encoding='utf8').read()
    if s.startswith('Your working directory') or s.startswith('/longhaul  (invoke'): continue
    lh=s.startswith('/longhaul ')
    if lh: s=s[len('/longhaul '):]
    wd=open(w).read().strip()
    s=f'Your working directory for this job is: {wd}\nWork only inside it (use absolute paths, cd there first).\n\n'+s
    if lh: s='/longhaul  (invoke the Skill tool with skill "longhaul" first, exactly as if the user had typed /longhaul)\n\n'+s
    open(p,'w',encoding='utf8').write(s)
