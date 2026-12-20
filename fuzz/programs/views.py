#!/usr/bin/env python3
"""Fuzzer for values that hold views.

usage: views.py [--seeds A..B] [--jobs N] [--no-valgrind] [--out DIR]
       views.py --show SEED     print the program of a seed
       views.py --one SEED      run one seed and print its verdict
  ACTUS=/path/to/actus selects the compiler (default: actus on PATH), WORK=/path its work
  directory (default: actus-fuzz-views in the temporary directory).

A program keeps views of owners and parameters in `Option[abs T]` holders, through branches,
loops, `case`, `?` and returns, and changes the owners. Oracles: what `check` accepts builds on
both back ends, runs under valgrind without an error, and prints the same on both.
A failure is kept as OUT/<kind>/<seed>.act with a .log beside it.
"""
import argparse, collections, concurrent.futures as cf, os, random, re, shutil, subprocess, sys, tempfile

ACTUS = os.environ.get('ACTUS') or shutil.which('actus') or 'actus'
WORK = os.environ.get('WORK') or os.path.join(tempfile.gettempdir(), 'actus-fuzz-views')
VALGRIND = ['valgrind', '-q', '--error-exitcode=99', '--leak-check=full', '--errors-for-leak-kinds=definite']

PRE = '''struct T { id: Int, erg b: Buffer, }
struct H { abs t: T, n: Int, }
%s
verb mkt(erg id: Int) -> T { return T { id: id, b: Buffer[id + 1], }; }
verb bl(abs t: T) -> Int { return buffer_length(buffer: abs t.b) * 10 + t.id; }
verb opt(abs t: T) -> Option[abs T] { return Option[abs T].Some(t); }
verb so(abs o: Option[abs T]) -> Int { return case abs o { Option.Some(x) => bl(t: abs x), Option.None => 7, }; }
verb back(erg o: Option[abs T]) -> Option[abs T] { return o; }
verb try(abs t: T, erg c: Int) -> Result[abs T, Int] { if c > 2 { return Err(c); } return Ok(t); }
verb bad(abs t: T, erg c: Int) -> Result[Int, Option[abs T]] { if c > 2 { return Err(opt(t: abs t)); } return Ok(t.id); }
'''
class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed); self.n = 0; self.k = 0
    def name(self, p): self.n += 1; return f'{p}{self.n}'
    def num(self): self.k = (self.k + 1) % 50; return self.k
    def source(self, sc):  # an owner or a parameter
        return self.r.choice([x for f in sc for x, t in f if t == 'T'] + ['a', 'b'])
    def holder(self, sc):
        hs = [x for f in sc for x, t in f if t == 'O']; return self.r.choice(hs) if hs else None
    def value(self, sc, depth=2):
        r = self.r.random(); h = self.holder(sc)
        if r < .42: return f'opt(t: abs {self.source(sc)})'
        if r < .5: return 'Option[abs T].None'
        if r < .78: return f'Option[abs T].Some(if c == {self.r.randint(0,2)} {{ {self.source(sc)} }} else {{ {self.source(sc)} }})'
        if r < .86 and depth: return f'if c == {self.r.randint(0,2)} {{ {self.value(sc, depth-1)} }} else {{ {self.value(sc, depth-1)} }}'
        if r < .93 and depth: return f'case c {{ {self.r.randint(0,2)} => {self.value(sc, depth-1)}, _ => {self.value(sc, depth-1)}, }}'
        return f'opt(t: abs {self.source(sc)})'
    def block(self, sc, d, loop):
        sc = sc + [[]]; body = [self.stmt(sc, d, loop) for _ in range(self.r.randint(1, 4))]; return ' '.join(body + self.used(sc))
    def used(self, sc): return [f's += so(o: abs {x});' for x, t in sc[-1] if t == 'O']
    def stmt(self, sc, d, loop):
        r = self.r.random(); h = self.holder(sc); ow = [x for f in sc for x, t in f if t == 'T']
        if r < .1: n = self.name('p'); sc[-1].append((n, 'T')); return f'erg {n} = mkt(id: {self.num()});'
        if r < .2 or not h: v = self.value(sc); n = self.name('h'); sc[-1].append((n, 'O')); return f'erg {n}: Option[abs T] = {v};'
        if r < .42: return f'{h} = {self.value(sc)};'
        if r < .48:
            g = self.holder(sc)
            if g == h: return f'{h} = {self.value(sc)};'
            return f'{g} = {self.r.choice([h, "back(o: erg " + h + ")"])}; {h} = opt(t: abs {self.source(sc)});'
        if r < .6: return f's += so(o: abs {h});'
        if r < .62 and ow: return self.r.choice(['{0} = mkt(id: {1});', '{0}.id = {1};', '{0}.b = Buffer[{1} + 1];']).format(self.r.choice(ow), self.num())
        if r < .69: n = self.name('v'); return f'abs {n} = ref case abs {h} {{ Option.Some(x{n}) => x{n}, Option.None => {self.source(sc)}, }}; s += bl(t: abs {n});'
        if r < .705: n = self.name('r'); return f'erg {n} = try(t: abs {self.source(sc)}, c: c); {h} = case dat {n} {{ Result.Ok(y{n}) => Option[abs T].Some(y{n}), Result.Err(_) => Option[abs T].None, }};'
        if r < .72: return f'if c == {self.r.randint(0,2)} {{ return s; }}' if self.ret == 'Int' else f'if c == {self.r.randint(0,2)} {{ return {h}; }}'
        if loop and r < .77: return f'if turn{loop} == {self.r.randint(0,2)} {{ {self.r.choice(["break", "continue"])}; }}'
        if d == 0: return f's += so(o: abs {h});'
        if r < .88:
            e = f' else {{ {self.block(sc, d-1, loop)} }}' if self.r.random() < .5 else ''
            return f'if c == {self.r.randint(0,2)} {{ {self.block(sc, d-1, loop)} }}{e}'
        if r < .96: self.n += 1; l = self.n; return f'for erg turn{l} in 0..3 {{ {self.block(sc, d-1, l)} }}'
        return f'{{ {self.block(sc, d-1, loop)} }}'
    def program(self):
        self.ret = self.r.choice(['Int', 'O', 'O', 'Try']); sc = [[]]
        drop = 'perform Drop for T { verb drop(ins self: T) { self.id = buffer_length(buffer: abs self.b); } }' if self.r.random() < .5 else ''
        body = [self.stmt(sc, 3, 0) for _ in range(self.r.randint(3, 9))]
        body += self.used(sc)
        ty = {'Int': 'Int', 'O': 'Option[abs T]', 'Try': 'Result[Int, Option[abs T]]'}[self.ret]
        if self.ret == 'Try':
            # the line goes in at a random place, so it names a parameter, which is in scope everywhere
            body.insert(self.r.randint(1, len(body)), f'erg e{self.n} = bad(t: abs {self.r.choice(["a", "b"])}, c: c)?; s += e{self.n};')
            body = [x.replace('return h', 'return Err(h').replace('return Err(h', 'return Err(h') for x in body]
            body = [re.sub(r'return (h\d+);', r'return Err(\1);', re.sub(r'return Err\((h\d+);', r'return Err(\1);', x)) for x in body]
            end = 'return Ok(s);'; show = 'case abs r { Result.Ok(n) => n, Result.Err(o) => so(o: abs o), }'
        elif self.ret == 'O': end = f'return {self.holder(sc) or "opt(t: abs a)"};'; show = 'so(o: abs r)'
        else: end = 'return s;'; show = 'r'
        return PRE % drop + f'verb f(abs a: T, abs b: T, erg c: Int) -> {ty} {{ erg s = 0; {" ".join(body)} {end} }}\n' \
            f'verb main() -> Int {{ erg a = mkt(id: 60); erg b = mkt(id: 70); for erg c in 0..4 {{ erg r = f(a: abs a, b: abs b, c: c); println(int: {show}); }} a = mkt(id: 80); println(int: a.id); return 0; }}\n'
def sh(command, timeout=60):
    try:
        done = subprocess.run(command, capture_output=True, timeout=timeout)
        return done.returncode, done.stdout.decode(errors='replace') + done.stderr.decode(errors='replace')
    except subprocess.TimeoutExpired: return 124, 'timeout'

def run(seed, valgrind=True):
    """The verdict of one seed: ('ok', ''), ('reject E....', message) or a fault and its log."""
    folder = os.path.join(WORK, f'w{seed}'); os.makedirs(folder, exist_ok=True)
    source = os.path.join(folder, 'main.act')
    with open(source, 'w') as f: f.write(Gen(seed).program())
    try:
        rc, out = sh([ACTUS, 'check', source])
        if rc:
            code = re.search(r'error\[(E\d+)\]', out)
            return ('reject ' + code.group(1), out) if code else ('check-crash', out)
        outputs = []
        for backend in ('llvm', 'cranelift'):
            program = os.path.join(folder, backend)
            rc, out = sh([ACTUS, 'build', source, '--backend', backend, '--emit', 'exe', '-o', program])
            if rc: return 'build-' + backend, out
            rc, out = sh((VALGRIND if valgrind else []) + [program])
            if rc: return 'run-' + backend, f'rc={rc}\n{out}'
            outputs.append(out)
        return ('ok', '') if outputs[0] == outputs[1] else ('diff', '\n---\n'.join(outputs))
    finally:
        shutil.rmtree(folder, ignore_errors=True)

def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--seeds', default='0..100'); p.add_argument('--jobs', type=int, default=4)
    p.add_argument('--no-valgrind', action='store_true'); p.add_argument('--out', default=os.path.join(WORK, 'out'))
    p.add_argument('--show', type=int); p.add_argument('--one', type=int)
    a = p.parse_args()
    if a.show is not None: print(Gen(a.show).program()); return
    if a.one is not None: print(*run(a.one, not a.no_valgrind)); return
    lo, hi = map(int, a.seeds.split('..')); tally = collections.Counter()
    with cf.ThreadPoolExecutor(min(a.jobs, 4)) as pool:
        for seed, (verdict, log) in zip(range(lo, hi), pool.map(lambda s: run(s, not a.no_valgrind), range(lo, hi))):
            tally[verdict] += 1
            if verdict != 'ok':
                kind = os.path.join(a.out, verdict.replace(' ', '_')); os.makedirs(kind, exist_ok=True)
                with open(os.path.join(kind, f'{seed}.act'), 'w') as f: f.write(Gen(seed).program())
                with open(os.path.join(kind, f'{seed}.log'), 'w') as f: f.write(log + '\n')
                if not verdict.startswith('reject'): print(seed, verdict, log.replace('\n', ' ')[:300], flush=True)
            if (seed + 1 - lo) % 100 == 0: print('...', seed + 1 - lo, dict(tally), flush=True)
    print('total', dict(tally))
    if any(v != 'ok' and not v.startswith('reject') for v in tally): sys.exit(1)

if __name__ == '__main__': main()
