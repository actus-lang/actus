#!/usr/bin/env python3
"""Fuzzer for arenas.

usage: arenas.py [--seeds A..B] [--jobs N] [--no-valgrind] [--out DIR]
       arenas.py --show SEED     print the program of a seed
       arenas.py --one SEED      run one seed and print its verdict
  ACTUS=/path/to/actus selects the compiler (default: actus on PATH), WORK=/path its work
  directory (default: actus-fuzz-arenas in the temporary directory).

Odd seeds place values in arenas and replace, move, lend and end the arenas in branches and loops,
and read the values. Even seeds make programs of one path that copy placed values into holders,
rename places, reset and refill arenas and read, and a model tells what each read prints or that
the program is E1079. Each read prints the number the value was made with, on both back ends and
under valgrind. A failure is kept as OUT/<kind>/<seed>.act with a .log beside it.
"""
import argparse, collections, concurrent.futures as cf, os, random, re, shutil, subprocess, sys, tempfile

ACTUS = os.environ.get('ACTUS') or shutil.which('actus') or 'actus'
WORK = os.environ.get('WORK') or os.path.join(tempfile.gettempdir(), 'actus-fuzz-arenas')
MANIFEST = '[package]\nname = "t"\nversion = "0.1.0"\nedition = "alpha"\nentry = "main"\n\n[build]\nruntime = "std"\n'
VALGRIND = ['valgrind', '-q', '--error-exitcode=99', '--leak-check=full', '--errors-for-leak-kinds=definite,indirect,possible']

PRE='''struct Plain { id: Int, b: Int, }
struct Node { erg id: Int, erg bytes: Buffer, }
struct Hold { erg a: Arena[512], erg k: Int, }
struct Wrap { erg p: Plain, k: Int, }
perform Drop for Node { verb drop(ins self: Node) { self.bytes[0] = 1; } }
verb pl(erg id: Int) -> Plain { return Plain { id: id, b: 0, }; }
verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[2], }; }
verb look(abs p: Plain) -> abs Plain { return p; }
verb scratch(ins a: Arena[512], erg id: Int) { erg x = place(arena: ins a, value: dat pl(id: id)); erg n = place(arena: ins a, value: dat node(id: id)); println(int: x.id + n.id); }
verb take(dat a: Arena[512], erg id: Int) { erg x = place(arena: ins a, value: dat pl(id: id)); println(int: x.id); a = Arena[512](); erg y = place(arena: ins a, value: dat pl(id: id)); println(int: y.id); }
verb pass(dat a: Arena[512]) -> Arena[512] { return a; }
verb same[T](dat t: T) -> T { return t; }
verb end(dat p: Plain) -> Int { return p.id; }
'''
class Gen:
    def __init__(self,r): self.r=r; self.n=0; self.id=0
    def name(self,k): self.n+=1; return f'{k}{self.n}'
    def new(self): self.id+=1; return self.id
    def pick(self,sc,kind):
        c=[n for fr in sc for n,k in fr.items() if k==kind]
        return self.r.choice(c) if c else None
    def arena(self,sc):
        a,h=self.pick(sc,'a'),self.pick(sc,'h')
        o=[x for x in (a,h and h+'.a') if x]
        return self.r.choice(o) if o else None
    # a statement is (text lines, sim function(env,out))
    def stmt(self,sc,d):
        r=self.r; k=r.choice(S)
        return getattr(self,k)(sc,d)
    def declA(self,sc,d):
        n=self.name('a'); t=f'erg {n} = Arena[512]();';
        m=self.pick(sc,'a')
        if m and self.r.random()<.35: t=f'erg {n} = {self.r.choice([m,f"pass(a: dat {m})"])};'
        sc[-1][n]='a'; return ('s',t,None)
    def setA(self,sc,d):
        n=self.arena(sc)
        if not n: return None
        m=self.pick(sc,'a'); v='Arena[512]()'
        if m and self.r.random()<.3: v=self.r.choice([m,f'pass(a: dat {m})'])
        return ('s',f'{n} = {v};',None)
    def declH(self,sc,d):
        n=self.name('h'); m=self.pick(sc,'a'); v=m if m and self.r.random()<.5 else 'Arena[512]()'
        sc[-1][n]='h'; return ('s',f'erg {n} = Hold {{ a: {v}, k: 1, }};',None)
    def setH(self,sc,d):
        n=self.pick(sc,'h')
        if not n: return None
        m=self.r.choice([self.pick(sc,'a'),'Arena[512]()'])
        return ('s',f'{n} = Hold {{ a: {m or "Arena[512]()"}, k: 1, }};',None)
    def val(self,sc):
        a=self.arena(sc); x=self.pick(sc,'x'); r=self.r.random()
        if a and r<.6:
            i=self.new(); return f'place(arena: ins {a}, value: dat pl(id: {i}))',('c',i)
        if x and r<.8: return self.r.choice([x,f'same(t: dat {x})']),('v',x)
        i=self.new(); return f'pl(id: {i})',('c',i)
    def declX(self,sc,d):
        v,m=self.val(sc); n=self.name('x'); sc[-1][n]='x'; return ('s',f'erg {n} = {v};',('set',n,m,True))
    def setX(self,sc,d):
        n=self.pick(sc,'x')
        if not n: return None
        v,m=self.val(sc); return ('s',f'{n} = {v};',('set',n,m,False))
    def condX(self,sc,d):
        x=self.pick(sc,'x'); y=self.pick(sc,'x')
        if not x or x==y: return None
        n=self.name('x'); sc[-1][n]='x'
        return ('s',f'erg {n} = if c == 1 {{ drop({y}); {x} }} else {{ drop({x}); {y} }};',('set',n,('v',x),True))
    def caseX(self,sc,d):
        x=self.pick(sc,'x')
        if not x: return None
        a=self.arena(sc); n=self.name('x'); sc[-1][n]='x'
        return ('s',f'erg {n} = case c {{ 1 => {x}, _ => pl(id: 0), }};',('set',n,('v',x),True))
    def prX(self,sc,d):
        x=self.pick(sc,'x')
        if not x: return None
        return ('s',f'println(int: {x}.id);',('pr',x))
    def endX(self,sc,d):
        x=self.pick(sc,'x')
        if not x: return None
        return ('s',f'println(int: end(p: dat {x}));',('pr',x))
    def viewX(self,sc,d):
        x=self.pick(sc,'x')
        if not x: return None
        v=self.name('v'); sc[-1][v]='v'
        return ('s',self.r.choice([f'abs {v} = ref {x};',f'abs {v} = ref look(p: abs {x});']),('set',v,('v',x),True))
    def prV(self,sc,d):
        x=self.pick(sc,'v')
        if not x: return None
        return ('s',f'println(int: {x}.id);',('pr',x))
    def optX(self,sc,d):
        x=self.pick(sc,'x')
        if not x: return None
        o=self.name('o'); sc[-1][o]='o'; t=self.r.choice(['Plain','abs Plain'])
        return ('s',f'erg {o} = Option[{t}].Some({x});',('set',o,('v',x),True))
    def prO(self,sc,d):
        x=self.pick(sc,'o')
        if not x: return None
        return ('s',f'println(int: case abs {x} {{ Option.Some(p) => p.id, Option.None => 0, }});',('pr',x))
    def wrapX(self,sc,d):
        x=self.pick(sc,'x')
        if not x: return None
        o=self.name('w'); sc[-1][o]='w'
        return ('s',f'erg {o} = Wrap {{ p: {x}, k: 1, }};',('set',o,('v',x),True))
    def prW(self,sc,d):
        x=self.pick(sc,'w')
        if not x: return None
        return ('s',f'println(int: {x}.p.id);',('pr',x))
    def declN(self,sc,d):
        a=self.arena(sc)
        if not a: return None
        n=self.name('n'); i=self.new(); sc[-1][n]='n'; return ('s',f'erg {n} = place(arena: ins {a}, value: dat node(id: {i}));',('set',n,('c',i),True))
    def prN(self,sc,d):
        x=self.pick(sc,'n')
        if not x: return None
        return ('s',f'println(int: {x}.id);',('pr',x))
    def dropN(self,sc,d):
        x=self.pick(sc,self.r.choice('nax'))
        return x and ('s',f'drop({x});',None)
    def scratch(self,sc,d):
        a=self.arena(sc)
        if not a: return None
        i=self.new(); return ('s',f'scratch(a: ins {a}, id: {i});',('out',2*i))
    def take(self,sc,d):
        a=self.pick(sc,'a')
        if not a: return None
        i=self.new(); return ('s',f'take(a: dat {a}, id: {i});',('out2',i))
    def ifs(self,sc,d):
        if d>2: return None
        c=self.r.choice([1,2]); t=self.block(sc,d+1,self.r.randint(1,4)); e=self.block(sc,d+1,self.r.randint(0,3)) if self.r.random()<.5 else None
        return ('if',c,t,e)
    def loop(self,sc,d):
        if d>2: return None
        return ('for',self.name('k'),self.r.choice([2,3]),self.block(sc,d+1,self.r.randint(1,5)))
    def blk(self,sc,d):
        if d>2: return None
        return ('b',self.block(sc,d+1,self.r.randint(1,4)))
    def block(self,sc,d,n):
        sc.append({}); out=[]
        for _ in range(n):
            st=self.stmt(sc,d)
            if st: out.append(st)
        sc.pop(); return out
S=['declA','declA','setA','setA','declH','setH','declX','declX','declX','setX','setX','condX','caseX','prX','prX','prX','endX','viewX','prV','optX','prO','wrapX','prW','declN','prN','dropN','dropN','scratch','take','ifs','loop','blk']
def text(b,ind):
    o=[]; t='    '*ind
    for s in b:
        if s[0]=='s': o.append(t+s[1])
        elif s[0]=='if':
            o.append(f'{t}if c == {s[1]} {{'); o+=text(s[2],ind+1)
            if s[3] is not None: o.append(t+'} else {'); o+=text(s[3],ind+1)
            o.append(t+'}')
        elif s[0]=='for': o.append(f'{t}for erg {s[1]}: Int in 0..{s[2]} {{'); o+=text(s[3],ind+1); o.append(t+'}')
        else: o.append(t+'{'); o+=text(s[1],ind+1); o.append(t+'}')
    return o
def run(b,env,out):
    for s in b:
        if s[0]=='s':
            m=s[2]
            if not m: continue
            if m[0]=='set': env[m[1]]=m[2][1] if m[2][0]=='c' else env.get(m[2][1])
            elif m[0]=='pr': out.append(env.get(m[1]))
            elif m[0]=='out': out.append(m[1])
            elif m[0]=='out2': out+=[m[1],m[1]]
        elif s[0]=='if':
            if s[1]==1: run(s[2],env,out)
            elif s[3]: run(s[3],env,out)
        elif s[0]=='for':
            for _ in range(s[2]): run(s[3],env,out)
        else: run(s[1],env,out)

CPRE='''struct Plain { id: Int, b: Int, }
struct Node { erg id: Int, erg bytes: Buffer, }
struct BoxP { erg n: Plain, k: Int, }
struct BoxN { erg n: Node, k: Int, }
enum KindP { One(Plain), Two, }
enum KindN { One(Node), Two, }
perform Drop for Node { verb drop(ins self: Node) { self.bytes[0] = 1; } }
verb pl(erg id: Int) -> Plain { return Plain { id: id, b: 0, }; }
verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[2], }; }
verb same[T](dat t: T) -> T { return t; }
'''
def copies(seed):
    """A program of one path that places values, renames places, copies them into holders, resets
    and refills arenas and reads. The model tells what each read prints, or that the program is
    E1079: a place is read after its arena was reset, or an arena is reset while a placed owner
    with a buffer lives in it (REQ-OWN-0100, REQ-OWN-0103)."""
    r=random.Random(seed); lines=['erg a0 = Arena[512]();','erg a1 = Arena[512]();']
    gen={'a0':0,'a1':0}; live={}; n=[0]; vid=[0]; out=[]
    def name(k): n[0]+=1; return f'{k}{n[0]}'
    def reject(): return lines,[],True
    for _ in range(r.randint(6,22)):
        op=r.choice(['place','place','place','rename','cond','copy','copy','copy','reset','read','read','read','drop'])
        names=[k for k in live]
        if op=='place':
            a=r.choice(['a0','a1']); ty=r.choice('PPN'); vid[0]+=1; v=vid[0]; p=name('p')
            mk=f'pl(id: {v})' if ty=='P' else f'node(id: {v})'
            lines.append(f'erg {p} = place(arena: ins {a}, value: dat {mk});')
            live[p]=dict(kind='place',a=a,g=gen[a],v=v,ty=ty,read=f'{p}.id')
        elif op in('rename','cond') and names:
            x=r.choice(names); b=live.pop(x)
            if b['kind']=='place' and b['g']!=gen[b['a']]: lines.append(f'erg {name("r")} = {x};'); return reject()
            if b['read']!=f'{x}.id': live[x]=b; continue
            y=name('r'); lines.append(f'erg {y} = {x};' if op=='rename' else f'erg {y} = if c == 1 {{ {x} }} else {{ {x} }};')
            live[y]=dict(b,read=f'{y}.id')
        elif op=='copy' and names:
            x=r.choice(names); b=live[x]
            if b['read']!=f'{x}.id': continue
            if b['kind']=='place' and b['g']!=gen[b['a']]:
                lines.append(f'erg {name("h")} = same(t: dat {x});'); return reject()
            live.pop(x); h=name('h'); t='Plain' if b['ty']=='P' else 'Node'; k='P' if b['ty']=='P' else 'N'
            form=r.randrange(6)
            if form==0: lines.append(f'erg {h} = Box{k} {{ n: {x}, k: 1, }};'); rd=f'{h}.n.id'
            elif form==1: lines.append(f'erg {h} = Option[{t}].Some({x});'); rd=f'case abs {h} {{ Option.Some(v) => v.id, Option.None => 0, }}'
            elif form==2: lines.append(f'erg {h} = Kind{k}.One({x});'); rd=f'case abs {h} {{ Kind{k}.One(v) => v.id, Kind{k}.Two => 0, }}'
            elif form==3: lines.append(f'erg {h} = Array[Option[{t}], 2](); {h}[1] = Option[{t}].Some({x});'); rd=f'case abs {h}[1] {{ Option.Some(v) => v.id, Option.None => 0, }}'
            elif form==4:
                z=f'pl(id: 0)' if k=='P' else 'node(id: 0)'
                lines.append(f'erg {h} = Box{k} {{ n: {z}, k: 1, }}; {h}.n = {x};'); rd=f'{h}.n.id'
            else: lines.append(f'erg {h} = same(t: dat {x});'); rd=f'{h}.id'
            live[h]=dict(kind='copy',v=b['v'],ty=b['ty'],read=rd)
        elif op=='reset':
            a=r.choice(['a0','a1'])
            lines.append(r.choice([f'{a} = Arena[512]();',f'drop({a}); {a} = Arena[512]();']))
            if any(b['kind']=='place' and b['a']==a and b['ty']=='N' and b['g']==gen[a] for b in live.values()): return reject()
            gen[a]+=1
        elif op=='read' and names:
            x=r.choice(names); b=live[x]
            lines.append(f'println(int: {b["read"]});')
            if b['kind']=='place' and b['g']!=gen[b['a']]: return reject()
            out.append(b['v'])
        elif op=='drop' and names:
            x=r.choice(names); b=live[x]
            if b['kind']=='place' and b['g']!=gen[b['a']]: continue
            if b['read']!=f'{x}.id': continue
            live.pop(x); lines.append(f'drop({x});')
    for x,b in live.items():
        if b['kind']=='place' and b['g']!=gen[b['a']]:
            if b['ty']=='N': return reject()
            continue
        lines.append(f'println(int: {b["read"]});'); out.append(b['v'])
    return lines,out,False
def program(seed):
    """The source of a seed, the numbers it must print, and whether it must be E1079."""
    if seed % 2 == 0:
        lines, out, expect_reject = copies(seed)
        return CPRE + 'verb run(erg c: Int) {\n    ' + '\n    '.join(lines) + '\n}\nverb main() -> Int { run(c: 1); return 0; }\n', out, expect_reject
    r = random.Random(seed); g = Gen(r); body = [('s', 'erg a0 = Arena[512]();', None)]
    body += g.block([{'a0': 'a'}], 0, r.randint(5, 14)); out = []; run(body, {}, out)
    return PRE + 'verb run(erg c: Int) {\n' + '\n'.join(text(body, 1)) + '\n}\nverb main() -> Int { run(c: 1); return 0; }\n', out, False

def sh(command, folder):
    try:
        done = subprocess.run(command, cwd=folder, capture_output=True, text=True, errors='replace', timeout=60)
        return done.returncode, done.stdout, done.stderr
    except subprocess.TimeoutExpired: return 124, '', 'timeout'

def judge(seed, valgrind=True):
    """The verdict of one seed: ('ok', ''), ('reject E....', message) or a fault and its log."""
    source, out, expect_reject = program(seed)
    folder = os.path.join(WORK, f'w{seed}'); os.makedirs(os.path.join(folder, 'src'), exist_ok=True)
    try:
        with open(os.path.join(folder, 'Actus.toml'), 'w') as f: f.write(MANIFEST)
        with open(os.path.join(folder, 'src', 'main.act'), 'w') as f: f.write(source)
        sh([ACTUS, 'lock'], folder); rc, o, e = sh([ACTUS, 'check'], folder)
        code = re.search(r'error\[(E\d+)\]', o + e)
        if expect_reject:
            if rc == 0: return 'unsound', 'the model expects E1079'
            if code and code.group(1) == 'E1079': return 'reject E1079 (expected)', ''
            return 'other-rejection', (o + e)[:600]
        if rc: return ('strict', (o + e)[:600]) if seed % 2 == 0 else ('reject ' + (code.group(1) if code else '?'), (o + e)[:600])
        for backend in ('llvm', 'cranelift'):
            binary = os.path.join(folder, backend)
            rc, o, e = sh([ACTUS, 'build', '--offline', '--emit', 'exe', '--backend', backend, '-o', binary], folder)
            if rc: return 'build-' + backend, (o + e)[:600]
            rc, o, e = sh((VALGRIND if valgrind else []) + [binary], folder)
            if rc or o.split() != [str(x) for x in out]:
                return 'run-' + backend, f'rc={rc} got {o.split()[:20]} want {out[:20]}\n{e[:600]}'
        return 'ok', ''
    finally:
        shutil.rmtree(folder, ignore_errors=True)

def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--seeds', default='0..100'); p.add_argument('--jobs', type=int, default=4)
    p.add_argument('--no-valgrind', action='store_true'); p.add_argument('--out', default=os.path.join(WORK, 'out'))
    p.add_argument('--show', type=int); p.add_argument('--one', type=int)
    a = p.parse_args()
    if a.show is not None:
        source, out, expect_reject = program(a.show); print(source); print('# want', 'E1079' if expect_reject else out); return
    if a.one is not None: print(*judge(a.one, not a.no_valgrind)); return
    lo, hi = map(int, a.seeds.split('..')); tally = collections.Counter()
    with cf.ThreadPoolExecutor(min(a.jobs, 4)) as pool:
        for seed, (verdict, log) in zip(range(lo, hi), pool.map(lambda s: judge(s, not a.no_valgrind), range(lo, hi))):
            tally[verdict] += 1
            if verdict != 'ok' and not verdict.endswith('(expected)'):
                kind = os.path.join(a.out, verdict.replace(' ', '_')); os.makedirs(kind, exist_ok=True)
                with open(os.path.join(kind, f'{seed}.act'), 'w') as f: f.write(program(seed)[0])
                with open(os.path.join(kind, f'{seed}.log'), 'w') as f: f.write(log + '\n')
                if not verdict.startswith('reject'): print(seed, verdict, log.replace('\n', ' ')[:300], flush=True)
            if (seed + 1 - lo) % 100 == 0: print('...', seed + 1 - lo, dict(tally), flush=True)
    print('total', dict(tally))
    if any(v != 'ok' and not v.startswith('reject') for v in tally): sys.exit(1)

if __name__ == '__main__': main()
