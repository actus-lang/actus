#!/usr/bin/env python3
"""Evaluation-order fuzzer for the Actus compiler.

usage: order.py --seeds A..B [--out DIR] [--no-valgrind]     run a range of seeds
       order.py --show SEED                                  print the program of a seed and what it must print
       order.py --one SEED                                   run one seed and print its verdict
  ACTUS=/path/to/actus selects the compiler (default: actus on PATH), WORK=/path its work
  directory (default: actus-fuzz-order in the temporary directory).

A program is made as a tree, printed as Actus and run by the interpreter below, which evaluates
every part once, in the order it is written. Verbs trace what they do, so the output of a program
is the trace of its calls, reads, releases and exits. Oracles: check accepts => both builds succeed;
each back end prints exactly the trace; valgrind is clean.
"""
import argparse, collections, multiprocessing, os, random, shutil, subprocess, sys, tempfile

ACTUS = os.environ.get('ACTUS') or shutil.which('actus') or 'actus'
WORK = os.environ.get('WORK') or os.path.join(tempfile.gettempdir(), 'actus-fuzz-order')
M = 1009

PRELUDE = '''struct P { a: Int, b: Int, }
struct N { erg buf: Buffer, id: Int, }
struct Q { erg n: N, k: Int, j: Int, }
struct R { erg x: N, k: Int, erg y: N, }
enum E { A(N, Int), B(Int, Int), C, }
perform Drop for N { verb drop(ins self: N) { println(int: 0 - self.id); } }
role W { verb wt(abs self: Self, erg k: Int) -> Int; }
perform W for N { verb wt(abs self: N, erg k: Int) -> Int { println(int: 61000 + self.id); return (self.id + k) % 1009; } }
verb say(erg n: Int) -> Int { println(int: 10000 + n); return n; }
verb tb(erg n: Int, erg b: Bool) -> Bool { println(int: 15000 + n); return b; }
verb bi(erg b: Bool) -> Int { return if b { 1 } else { 0 }; }
verb bump(ins x: Int, erg d: Int) -> Int { x = (x + d + 1) % 1009; println(int: 20000 + x); return x + 0; }
verb tick(ins x: Int, erg d: Int) -> Result[Int, Int] { x = (x + d + 1) % 1009; println(int: 30000 + x); if x % 11 == 0 { return Err(x + 0); } return Ok(x + 0); }
verb mk(ins c: Int) -> N { c += 1; println(int: 40000 + c); return N { buf: Buffer[2], id: c + 0, }; }
verb tn(ins c: Int) -> Result[N, Int] { c += 1; println(int: 45000 + c); if c % 9 == 0 { return Err(c + 0); } return Ok(N { buf: Buffer[2], id: c + 0, }); }
verb eat(dat n: N, erg k: Int) -> Int { println(int: 50000 + n.id); return (n.id + k) % 1009; }
verb look(abs n: N, erg k: Int) -> Int { println(int: 60000 + n.id); return (n.id * 3 + k) % 1009; }
verb poke(ins n: N, erg d: Int) -> Int { n.id = (n.id + d + 1) % 1009; println(int: 70000 + n.id); return n.id + 0; }
verb t3(erg a: Int, erg b: Int, erg d: Int) -> Int { return (a * 7 + b * 3 + d) % 1009; }
verb ab(abs a: Int, erg b: Int) -> Int { return (a * 5 + b) % 1009; }
verb readq(abs q: Q) -> Int { return (q.n.id + q.k * 3 + q.j * 5) % 1009; }
verb reade(abs e: E) -> Int { return case abs e { E.A(n, k) => (n.id + k) % 1009, E.B(x, y) => (x * 3 + y) % 1009, E.C => 8, }; }
'''

class Leave(Exception): pass
class Ret(Leave):
    def __init__(self, v): self.v = v
class Brk(Leave): pass
class Cnt(Leave): pass
class Stop(Exception): pass

# ------------------------------------------------------------------ interpreter
class Run:
    """Nodes are tuples (kind, ...). Scalars are ints and bools, an owner is a dict with `id`."""
    def __init__(self, seed_value):
        self.out, self.steps = [], 0
        self.env = {}
        # owners that are live, oldest first: [owner, scope depth]
        self.live = []
        self.depth = 0
        self.v0 = seed_value
    def say(self, n):
        self.out.append(n)
        if len(self.out) > 3000: raise Stop()
    def step(self):
        self.steps += 1
        if self.steps > 30000: raise Stop()
    # -- owners
    def hold(self, owner): self.live.append([owner, self.depth]); return owner
    def take(self, owner):
        for i in range(len(self.live) - 1, -1, -1):
            if self.live[i][0] is owner: del self.live[i]; return owner
        raise RuntimeError('owner is not held')
    def release(self, owner):
        if 'parts' in owner:
            for part in reversed(owner['parts']): self.release(part)
        else: self.say(-owner['id'])
    def leave_to(self, depth):
        while self.live and self.live[-1][1] > depth:
            owner, _ = self.live.pop(); self.release(owner)
    def scoped(self, f):
        self.depth += 1
        depth = self.depth
        try:
            result = f()
            # the value of a block leaves it before the owners of the block end
            if isinstance(result, dict) and any(o is result for o, _ in self.live):
                self.take(result); self.leave_to(depth - 1); self.depth = depth - 1; self.hold(result)
            else:
                self.leave_to(depth - 1)
            return result
        finally:
            self.depth = depth - 1
    # -- expressions
    def mk(self):
        e = self.env; e['cc'] += 1; self.say(40000 + e['cc']); return self.hold({'id': e['cc']})
    def ev(self, x):
        self.step(); return getattr(self, 'e_' + x[0])(*x[1:])
    def e_lit(self, n): return n
    def e_var(self, n): return self.env[n]
    def e_field(self, s, f): return self.env[s][f]
    def e_elem(self, a, i): i = self.ev(i); return self.env[a][i]
    def e_bin(self, op, a, b):
        a = self.ev(a); b = self.ev(b); return (a + b) % M if op == '+' else (a * b) % M
    def e_cmp(self, op, a, b):
        a = self.ev(a); b = self.ev(b); return a < b if op == '<' else a == b if op == '==' else a >= b
    def e_and(self, a, b): return self.ev(a) and self.ev(b)
    def e_or(self, a, b): return self.ev(a) or self.ev(b)
    def e_not(self, a): return not self.ev(a)
    def e_beq(self, a, b): a = self.ev(a); b = self.ev(b); return a == b
    def e_tb(self, n, b): b = self.ev(b); self.say(15000 + n); return b
    def e_bi(self, b): return 1 if self.ev(b) else 0
    def e_say(self, a): v = self.ev(a); self.say(10000 + v); return v
    def ref(self, place):
        if place[0] == 'var': return self.env, place[1]
        if place[0] == 'field': return self.env[place[1]], place[2]
        i = self.ev(place[2]); return self.env[place[1]], i
    def e_bump(self, place, d):
        c, k = self.ref(place); d = self.ev(d); c[k] = (c[k] + d + 1) % M; self.say(20000 + c[k]); return c[k]
    def e_tick(self, place, d):
        c, k = self.ref(place); d = self.ev(d); c[k] = (c[k] + d + 1) % M; self.say(30000 + c[k])
        if c[k] % 11 == 0: raise Ret(('Err', c[k]))
        return c[k]
    def e_t3(self, order, args):
        got = {}
        for name, a in zip(order, args): got[name] = self.ev(a)
        return (got['a'] * 7 + got['b'] * 3 + got['d']) % M
    def e_ab(self, a, b): a = self.ev(a); b = self.ev(b); return (a * 5 + b) % M
    def e_mk(self): return self.mk()
    def e_tn(self):
        e = self.env; e['cc'] += 1; self.say(45000 + e['cc'])
        if e['cc'] % 9 == 0: raise Ret(('Err', e['cc']))
        return self.hold({'id': e['cc']})
    def e_eat(self, n, k):
        n = self.ev(n); k = self.ev(k); self.take(n); self.say(50000 + n['id']); self.release(n); return (n['id'] + k) % M
    def e_look(self, n, k): k = self.ev(k); n = self.env[n]; self.say(60000 + n['id']); return (n['id'] * 3 + k) % M
    def e_wt(self, n, k):
        if n[0] == 'var':
            k = self.ev(k); n = self.env[n[1]]; self.say(61000 + n['id']); return (n['id'] + k) % M
        # the receiver is the value of the arm that is taken
        def arm(n2): return self.e_wt(n2, k)
        return self.pick(n, arm)
    def pick(self, c, f):
        if c[0] == 'pickif': return f(c[2]) if self.ev(c[1]) else f(c[3])
        raise RuntimeError(c)
    def e_pickid(self, c):
        def arm(x):
            if x[0] == 'var': return self.env[x[1]]['id']
            n = self.ev(x); self.take(n); self.release(n); return n['id']
        return self.pick(c, arm)
    def e_poke(self, n, d): d = self.ev(d); n = self.env[n]; n['id'] = (n['id'] + d + 1) % M; self.say(70000 + n['id']); return n['id']
    def e_readq(self, n, k, j):
        q = self.ev(('mkq', n, k, j)); self.take(q); v = q['k']; self.release(q); return v
    def e_if(self, c, a, b): return self.block(a) if self.ev(c) else self.block(b)
    def e_case(self, s, arms, rest):
        s = self.ev(s) % 3
        for v, body in arms:
            if v == s: return self.block(body)
        return self.block(rest)
    def block(self, b):
        stmts, value = b
        def f():
            for s in stmts: self.st(s)
            return None if value is None else self.ev(value)
        return self.scoped(f)
    # aggregates
    def e_mkq(self, n, k, j):
        n = self.ev(n); k = self.ev(k); j = self.ev(j); self.take(n); return self.hold({'parts': [n], 'k': k, 'j': j, 'id': n['id']})
    def e_mkr(self, x, k, y):
        x = self.ev(x); k = self.ev(k); y = self.ev(y); self.take(x); self.take(y); return self.hold({'parts': [x, y], 'k': k, 'id': 0})
    def e_mkea(self, n, k):
        n = self.ev(n); k = self.ev(k); self.take(n); return self.hold({'parts': [n], 'k': k, 'tag': 'A'})
    def e_mkeb(self, x, y): return ('B', self.ev(x), self.ev(y))
    # -- statements
    def st(self, s): self.step(); getattr(self, 's_' + s[0])(*s[1:])
    def s_set(self, place, v):
        i = self.ev(place[2]) if place[0] == 'elem' else None
        v = self.ev(v); self.store(place, i, v)
    def store(self, place, i, v):
        if place[0] == 'var': self.env[place[1]] = v
        elif place[0] == 'field': self.env[place[1]][place[2]] = v
        else: self.env[place[1]][i] = v
    def s_add(self, place, v):
        i = self.ev(place[2]) if place[0] == 'elem' else None
        old = self.env[place[1]] if place[0] == 'var' else self.env[place[1]][place[2]] if place[0] == 'field' else self.env[place[1]][i]
        v = self.ev(v); self.store(place, i, old + v)
        self.store(place, i, (old + v) % M)
    def s_decl(self, name, v): self.env[name] = self.ev(v)
    def s_print(self, v): self.say(self.ev(v))
    def s_expr(self, v): self.ev(v)
    def s_setp(self, a, b): a = self.ev(a); b = self.ev(b); self.env['p'] = {'a': a, 'b': b}
    def s_if(self, arms, rest):
        for c, b in arms:
            if self.ev(c): self.block(b); return
        if rest is not None: self.block(rest)
    def s_case(self, s, arms, rest): self.e_case(s, arms, rest)
    def s_for(self, name, lo, hi, body):
        lo = self.ev(lo); hi = self.ev(hi)
        for i in range(lo, hi):
            if name: self.env[name] = i
            base = self.depth
            try: self.block(body)
            except Brk: self.leave_to(base); self.depth = base; break
            except Cnt: self.leave_to(base); self.depth = base
    def s_loop(self, k, body):
        # loop { lk += 1; if lk > n { break; } body }
        base = self.depth
        n = 0
        while True:
            n += 1
            if n > k: break
            try: self.block(body)
            except Brk: self.leave_to(base); self.depth = base; break
            except Cnt: self.leave_to(base); self.depth = base
    def s_ret(self, kind, v): raise Ret((kind, self.ev(v)))
    def s_brk(self): raise Brk()
    def s_cnt(self): raise Cnt()
    def s_own(self, name, v):
        # the owner is declared once its value was made
        o = self.ev(v); self.take(o); self.hold(o); self.env[name] = o
    def s_newn(self, name, v):
        o = self.ev(v); self.take(o); old = self.env[name]
        for slot in self.live:
            if slot[0] is old: slot[0] = o
        self.release(old); self.env[name] = o
    def s_readq(self, name): q = self.env[name]; self.say((q['id'] + q['k'] * 3 + q['j'] * 5) % M)
    def s_readr(self, name): self.say(self.env[name]['k'])
    def s_reada(self, name): q = self.env[name]; self.say((q['parts'][0]['id'] + q['k']) % M)
    def s_readb(self, name): q = self.env[name]; self.say((q[1] * 3 + q[2]) % M)
    def s_declb(self, name, x, y): self.env[name] = self.ev(('mkeb', x, y))

    def verb(self, body):
        self.env = {'c0': self.v0, 'c1': 2, 'c2': 5, 'cc': 0, 'p': {'a': 3, 'b': 4}, 'a': [1, 2, 3, 4]}
        self.depth = 1
        o = self.mk(); self.env['n0'] = o
        o = self.mk(); self.env['n1'] = o
        try:
            for s in body: self.st(s)
            result = ('Ok', self.ev(('bin', '+', ('var', 'c0'), ('var', 'c1'))))
        except Ret as r: result = r.v
        self.leave_to(0)
        self.say(80000 + result[1] if result[0] == 'Ok' else 90000 + result[1])

    # elements are read and written modulo 4
    def e_mod4(self, e): return self.ev(e) % 4
    def s_seq(self, *ss): return [self.st(s) for s in ss]

# ------------------------------------------------------------------ printer
class Show:
    def __init__(self): self.k = 0
    def s_seq(self, *ss): return ' '.join(self.s(s) for s in ss)
    def e(self, x): return getattr(self, 'e_' + x[0])(*x[1:])
    def e_lit(self, n): return str(n)
    def e_var(self, n): return n
    def e_field(self, s, f): return f'{s}.{f}'
    def e_elem(self, a, i): return f'{a}[{self.ix(i)}]'
    def ix(self, i): return self.e(i)
    def e_mod4(self, e): return f'({self.e(e)}) % 4'
    def e_bin(self, op, a, b): return f'(({self.e(a)}) {op} ({self.e(b)})) % 1009'.replace('((', '((', 1)
    def e_cmp(self, op, a, b): return f'({self.e(a)}) {op} ({self.e(b)})'
    def e_and(self, a, b): return f'(({self.e(a)}) && ({self.e(b)}))'
    def e_or(self, a, b): return f'(({self.e(a)}) || ({self.e(b)}))'
    def e_not(self, a): return f'!({self.e(a)})'
    def e_beq(self, a, b): return f'(({self.e(a)}) == ({self.e(b)}))'
    def e_tb(self, n, b): return f'tb(n: {n}, b: {self.e(b)})'
    def e_bi(self, b): return f'bi(b: {self.e(b)})'
    def e_say(self, a): return f'say(n: {self.e(a)})'
    def e_bump(self, p, d): return f'bump(x: ins {self.e(p)}, d: {self.e(d)})'
    def e_tick(self, p, d): return f'tick(x: ins {self.e(p)}, d: {self.e(d)})?'
    def e_t3(self, order, args): return 't3(' + ', '.join(f'{n}: {self.e(a)}' for n, a in zip(order, args)) + ')'
    def e_ab(self, a, b): return f'ab(a: abs {self.e(a)}, b: {self.e(b)})'
    def e_mk(self): return 'mk(c: ins cc)'
    def e_tn(self): return 'tn(c: ins cc)?'
    def e_eat(self, n, k): return f'eat(n: dat {self.e(n)}, k: {self.e(k)})'
    def e_look(self, n, k): return f'look(n: abs {n}, k: {self.e(k)})'
    def e_wt(self, n, k): return f'wt(self: abs {n[1]}, k: {self.e(k)})' if n[0] == 'var' else f'wt(self: abs ({self.pickt(n)}), k: {self.e(k)})'
    def pickt(self, c): return f'if {self.e(c[1])} {{ {self.e(c[2])} }} else {{ {self.e(c[3])} }}'
    def e_pickid(self, c): return f'({self.pickt(c)}).id'
    def e_poke(self, n, d): return f'poke(n: ins {n}, d: {self.e(d)})'
    def e_readq(self, n, k, j): return f'({self.e(("mkq", n, k, j))}).k'
    def e_mkq(self, n, k, j): return f'Q {{ n: {self.e(n)}, k: {self.e(k)}, j: {self.e(j)}, }}'
    def e_mkr(self, x, k, y): return f'R {{ x: {self.e(x)}, k: {self.e(k)}, y: {self.e(y)}, }}'
    def e_mkea(self, n, k): return f'E.A({self.e(n)}, {self.e(k)})'
    def e_mkeb(self, x, y): return f'E.B({self.e(x)}, {self.e(y)})'
    def block(self, b, end=''):
        stmts, value = b
        tail = ''
        if value is not None:
            tail = self.e(value)
            # A tail with a `;` is a statement, and the grammar reads an `if` there as one without a value (E0003).
            if end and tail.startswith('if '): tail = f'({tail})'
            tail = ' ' + tail + end
        return '{ ' + ' '.join(self.s(s) for s in stmts) + tail + ' }'
    def e_if(self, c, a, b): return f'if {self.e(c)} {self.block(a)} else {self.block(b)}'
    def e_case(self, s, arms, rest):
        def arm(b): return self.e(b[1]) if not b[0] and b[1] is not None else self.block(b, ';')
        return f'case ({self.e(s)}) % 3 {{ ' + ''.join(f'{v} => {arm(b)}, ' for v, b in arms) + f'_ => {arm(rest)}, }}'
    def s(self, s): return getattr(self, 's_' + s[0])(*s[1:])
    def s_set(self, p, v): return f'{self.e(p)} = {self.e(v)};'
    def s_add(self, p, v):
        return f'{self.e(p)} += {self.e(v)};' + (f' {self.e(p)} = {self.e(p)} % 1009;' if p[0] != 'elem' else f' wrap(a: ins a);')
    def s_decl(self, n, v): return f'erg {n}: Int = {self.e(v)};'
    def s_print(self, v): return f'println(int: {self.e(v)});'
    def s_expr(self, v): return f'{self.e(v)};'
    def s_setp(self, a, b): return f'p = P {{ a: {self.e(a)}, b: {self.e(b)}, }};'
    def s_if(self, arms, rest):
        return ' else '.join(f'if {self.e(c)} {self.block(b)}' for c, b in arms) + (f' else {self.block(rest)}' if rest is not None else '')
    def s_case(self, s, arms, rest):
        return f'case ({self.e(s)}) % 3 {{ ' + ''.join(f'{v} => {self.block(b)}, ' for v, b in arms) + f'_ => {self.block(rest)}, }};'
    def s_for(self, name, lo, hi, body):
        return f'for erg {name}: Int in {self.e(lo)}..{self.e(hi)} {self.block(body)}'
    def s_loop(self, k, body):
        self.k += 1; n = f'lk{self.k}'
        return f'erg {n} = 0; loop {{ {n} += 1; if {n} > {k} {{ break; }} {self.block(body)[1:-1]} }}'
    def s_ret(self, kind, v): return f'return {kind}({self.e(v)});'
    def s_brk(self): return 'break;'
    def s_cnt(self): return 'continue;'
    def s_own(self, n, v): return f'erg {n} = {self.e(v)};'
    def s_newn(self, n, v): return f'{n} = {self.e(v)};'
    def s_readq(self, n): return f'println(int: readq(q: abs {n}));'
    def s_readr(self, n): return f'println(int: {n}.k);'
    def s_reada(self, n): return f'println(int: reade(e: abs {n}));'
    def s_readb(self, n): return f'println(int: reade(e: abs {n}));'
    def s_declb(self, n, x, y): return f'erg {n} = {self.e(("mkeb", x, y))};'


# ------------------------------------------------------------------ generator
class Gen:
    def __init__(self, seed): self.r = random.Random(seed); self.n = 0
    def name(self, p): self.n += 1; return f'{p}{self.n}'
    def pick(self, *opts):
        total = sum(w for w, _ in opts); x = self.r.random() * total
        for w, f in opts:
            x -= w
            if x < 0: return f()
        return opts[-1][1]()
    # ctx: t `?` may stand here, l the statements of an arm may leave, o in a loop, b roots lent, v scalars in scope,
    #      i this is the arm of a value (a `?` in a nested conditional or loop is E1016 there)
    def sub(self, c, **k): d = dict(c); d.update(k); return d
    def scalar(self, c): return ('var', self.r.choice(c['v']))
    def place(self, c, d):
        opts: list[tuple] = [p for p in (('var', 'c0'), ('var', 'c1'), ('var', 'c2'), ('field', 'p', 'a'), ('field', 'p', 'b')) if p[1] not in c['b']]
        if 'a' not in c['b']: opts.append(('elem', 'a', ('lit', self.r.randrange(4))))
        return self.r.choice(opts) if opts else None
    def index(self, c, d):
        return ('lit', self.r.randrange(4)) if d <= 0 or self.r.random() < .5 else ('mod4', self.ex(c, d - 1))
    def leaf(self, c):
        return self.pick((2, lambda: ('lit', self.r.randrange(9))), (5, lambda: self.scalar(c)),
                         (2, lambda: ('field', 'p', self.r.choice('ab'))), (2, lambda: ('elem', 'a', ('lit', self.r.randrange(4)))),
                         (1, lambda: ('field', self.r.choice(['n0', 'n1']), 'id')))
    def ex(self, c, d):
        if d <= 0: return self.leaf(c)
        a = self.sub(c, t=False)      # an argument: no `?`
        return self.pick(
            (2, lambda: self.leaf(c)),
            (5, lambda: ('bin', self.r.choice('+*'), self.ex(c, d - 1), self.ex(c, d - 1))),
            (3, lambda: ('say', self.ex(a, d - 1))),
            (4, lambda: self.lend('bump', a, d)),
            (4 if c['t'] else 0, lambda: self.lend('tick', a, d)),
            (3, lambda: ('t3', self.r.sample('abd', 3), [self.ex(a, d - 1) for _ in range(3)])),
            (2, lambda: ('ab', self.r.choice([self.scalar(c), ('field', 'p', 'a'), ('elem', 'a', self.index(a, d - 1))]), self.ex(a, d - 1))),
            (4, lambda: ('if', self.bo(c, d - 1), *self.arms2(c, d - 1))),
            (3, lambda: ('case', self.ex(c, d - 1), [(v, self.arm(c, d - 1, True)) for v in self.r.sample([0, 1, 2], 2)], self.arm(c, d - 1))),
            (2, lambda: ('bi', self.bo(a, d - 1))),
            (2, lambda: ('elem', 'a', self.index(c, d - 1))),
            (2, lambda: ('look', self.r.choice(['n0', 'n1']), self.ex(a, d - 1))),
            (2, lambda: self.weigh(a, d)),
            (2, lambda: ('eat', ('mk',), self.ex(a, d - 1))),
            (2, lambda: self.pokes(a, d)),
            (2, lambda: ('readq', self.owner(c), self.ex(c, d - 1), self.ex(c, d - 1))),
            (2, lambda: ('pickid', ('pickif', self.bo(a, d - 1), self.own1(), self.own1()))))
    def arms2(self, c, d):
        pair = [self.arm(c, d, True), self.arm(c, d)]; self.r.shuffle(pair); return pair
    def own1(self): return self.r.choice([('var', 'n0'), ('var', 'n1'), ('mk',)])
    def owner(self, c): return ('tn',) if c['t'] and self.r.random() < .4 else ('mk',)
    def receiver(self, c, d):
        if self.r.random() < .6: return ('var', self.r.choice(['n0', 'n1']))
        return ('pickif', self.bo(self.sub(c, l=False), d - 1), ('var', 'n0'), ('var', 'n1'))
    def weigh(self, c, d):
        n = self.receiver(c, d)
        # an argument that may leave is not written into both arms of a receiver
        return ('wt', n, self.leaf(c) if n[0] == 'pickif' else self.ex(c, d - 1))
    def lend(self, kind, c, d):
        p = self.place(c, d)
        if p is None: return self.leaf(c)
        return (kind, p, self.ex(self.sub(c, b=c['b'] | {p[1]}), d - 1))
    def pokes(self, c, d):
        n = [x for x in ('n0', 'n1') if x not in c['b']]
        if not n: return self.leaf(c)
        n = self.r.choice(n); return ('poke', n, self.ex(self.sub(c, b=c['b'] | {n}), d - 1))
    def bo(self, c, d):
        if d <= 0: return ('cmp', self.r.choice(['<', '==', '>=']), self.leaf(c), self.leaf(c))
        return self.pick(
            (4, lambda: ('cmp', self.r.choice(['<', '==', '>=']), self.ex(c, d - 1), self.ex(c, d - 1))),
            (3, lambda: ('and', self.bo(c, d - 1), self.bo(c, d - 1))),
            (3, lambda: ('or', self.bo(c, d - 1), self.bo(c, d - 1))),
            (1, lambda: ('not', self.bo(c, d - 1))),
            (1, lambda: ('beq', self.bo(c, d - 1), self.bo(c, d - 1))),
            (2, lambda: ('tb', self.r.randrange(900), self.bo(self.sub(c, t=False), d - 1))))
    def arm(self, c, d, leave=False):
        """the arm of a value: statements and a value, or an exit"""
        r = self.r; c = self.sub(c, t=c['q'] and r.random() < .5)
        inner = self.sub(c, t=False) if True else c
        stmts = []
        if r.random() < .5:
            for _ in range(r.randrange(1, 3)): stmts.append(self.stmt(self.sub(inner, i=True), d, True))
        if c['l'] and leave and r.random() < .3:
            stmts.append(self.leave(inner, d));
            return (stmts, None) if False else self.exit_arm(stmts)
        return (stmts, self.ex(c, d - 1))
    def exit_arm(self, stmts): return (stmts, None)
    def leave(self, c, d):
        if c['o'] and self.r.random() < .6: return self.r.choice([('brk',), ('cnt',)])
        return ('ret', self.r.choice(['Ok', 'Err']), self.ex(self.sub(c, t=False, l=False), d - 1))
    def writes(self, c):
        return [p for p in (('var', 'c0'), ('var', 'c1'), ('var', 'c2'), ('field', 'p', 'a'), ('field', 'p', 'b')) if p[1] not in c['b']]
    def stmt(self, c, d, in_arm=False):
        r = self.r
        w = self.writes(c)
        def target(): return r.choice(w) if r.random() < .6 or 'a' in c['b'] else ('elem', 'a', self.index(self.sub(c, t=False), d - 1))
        def decl():
            v = ('decl', self.name('v'), self.ex(c, d)); c['v'] = c['v'] + [v[1]]; return v
        def loop():
            i = self.name('ix'); k = self.sub(c, o=True, l=c['l'], t=c['t'] and not c['i'], v=c['v'] + [i])
            return ('for', i, ('lit', 0), ('lit', r.randrange(1, 4)), (self.body(k, d - 1, r.randrange(1, 4)), None))
        def rep():
            k = self.sub(c, o=True, t=c['t'] and not c['i']); return ('loop', r.randrange(1, 4), (self.body(k, d - 1, r.randrange(1, 4)), None))
        def cond():
            k = self.sub(c, t=c['t'] and not c['i']); arms = [(self.bo(k, d - 1), (self.body(k, d - 1, r.randrange(1, 3)), None)) for _ in range(r.choice([1, 1, 2, 3]))]
            return ('if', arms, (self.body(k, d - 1, r.randrange(1, 3)), None) if r.random() < .6 else None)
        def casest():
            k = self.sub(c, t=c['t'] and not c['i'])
            return ('case', self.ex(k, d - 1), [(v, (self.body(k, d - 1, 1), None)) for v in r.sample([0, 1, 2], 2)], (self.body(k, d - 1, 1), None))
        opts = [(4, lambda: ('set', target(), self.ex(c, d))), (3, lambda: ('add', target(), self.ex(c, d))), (3, decl),
                (4, lambda: ('print', self.ex(self.sub(c, t=False), d)))]
        if not w: opts = [(3, decl), (4, lambda: ('print', self.ex(self.sub(c, t=False), d)))]
        elif 'p' not in c['b']: opts.append((1, lambda: ('setp', self.ex(c, d), self.ex(c, d))))
        if d > 0:
            # the arm of a value takes no `if` statement (E0003, E1025)
            opts += [(0 if in_arm else 3, cond), (2, casest), (2, loop), (1, rep)]
            if not in_arm or True:
                opts += [(3, lambda: self.owned(c, d)), (2, lambda: ('expr', ('eat', ('mk',), self.ex(self.sub(c, t=False), d - 1))))]
            if not c['b'] & {'n0', 'n1'} and not in_arm: opts.append((1, lambda: ('newn', r.choice(['n0', 'n1']), ('mk',))))
        if c['l'] and r.random() < .04: return self.leave(c, d)
        return self.pick(*opts)
    def owned(self, c, d):
        n = self.name('q'); r = self.r
        return self.pick((4, lambda: ('seq', ('own', n, ('mkq', self.owner(c), self.ex(c, d - 1), self.ex(c, d - 1))), ('readq', n))),
                         (2, lambda: ('seq', ('own', n, ('mkr', self.owner(c), self.ex(c, d - 1), self.owner(c))), ('readr', n))),
                         (2, lambda: ('seq', ('own', n, ('mkea', self.owner(c), self.ex(c, d - 1))), ('reada', n))),
                         (1, lambda: ('seq', ('declb', n, self.ex(c, d - 1), self.ex(c, d - 1)), ('readb', n))))
    def body(self, c, d, count):
        c = dict(c); c['v'] = list(c['v']); out = []
        for _ in range(count):
            s = self.stmt(c, d); out.append(s)
            if s[0] in ('ret', 'brk', 'cnt'): break
        return out
    def program(self):
        c = dict(t=True, q=True, l=True, o=False, b=frozenset(), v=['c0', 'c1', 'c2'], i=False)
        return self.body(c, 3, self.r.randrange(3, 7))


def source(body):
    show = Show()
    text = '\n  '.join(show.s(s) for s in body)
    return (PRELUDE + 'verb wrap(ins a: Array[Int, 4]) { for erg i in 0..4 { a[i] = a[i] % 1009; } return; }\n'
            'verb run(erg s: Int) -> Result[Int, Int] {\n  erg c0 = s; erg c1 = 2; erg c2 = 5; erg cc = 0; erg p = P { a: 3, b: 4, };\n'
            '  erg a = Array[Int, 4](); a[0] = 1; a[1] = 2; a[2] = 3; a[3] = 4; erg n0 = mk(c: ins cc); erg n1 = mk(c: ins cc);\n  '
            + text + '\n  return Ok((c0 + c1) % 1009);\n}\n'
            'verb main() -> Int { for erg s: Int in 0..3 { erg r = run(s: s * 4); println(int: case dat r { Result.Ok(v) => 80000 + v, Result.Err(v) => 90000 + v, }); } return 0; }\n')

def expected(body):
    out = []
    for s in range(3):
        r = Run(s * 4); r.verb(body); out += r.out
    return out

def has_exit_last(body): return bool(body) and body[-1][0] in ('ret',)

def make(seed):
    body = Gen(seed).program()
    if has_exit_last(body): body = body[:-1]
    return body

def sh(args, cwd, out, t=60):
    with open(os.path.join(cwd, out), 'wb') as f:
        try: return subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT, timeout=t).returncode
        except subprocess.TimeoutExpired: return 'timeout'

def run(seed, valgrind=True):
    body = make(seed)
    try: want = expected(body)
    except Stop: return 'skip', ''
    except RecursionError: return 'skip', ''
    d = os.path.join(WORK, f'w{os.getpid()}'); shutil.rmtree(d, ignore_errors=True); os.makedirs(os.path.join(d, 'src'))
    open(os.path.join(d, 'Actus.toml'), 'w').write('[package]\nname = "t"\nversion = "0.1.0"\nedition = "alpha"\nentry = "main"\n\n[build]\nruntime = "std"\n')
    open(os.path.join(d, 'src/main.act'), 'w').write(source(body))
    text = lambda f: open(os.path.join(d, f), errors='replace').read()
    sh([ACTUS, 'lock'], d, 'lock.out')
    rc = sh([ACTUS, 'check'], d, 'check.out')
    if rc != 0:
        t = text('check.out')
        if 'panicked' in t or rc == 'timeout': return 'check-panic', t[:1500]
        first = next((l for l in t.splitlines() if 'error[' in l), t[:200])
        return ('reject ' + first.split('error[')[-1][:5], first) if 'error[' in first else ('check-crash', t[:1500])
    for b in ('llvm', 'cranelift'):
        rc = sh([ACTUS, 'build', '--backend', b, '--emit', 'exe', '-o', 'p_' + b], d, 'build.out', 120)
        if rc != 0: return 'build-' + b, text('build.out')[:1500]
        cmd = ['./p_' + b]
        if valgrind: cmd = ['valgrind', '-q', '--error-exitcode=99', '--leak-check=full', '--errors-for-leak-kinds=definite', '--log-file=vg.out'] + cmd
        rc = sh(cmd, d, 'run.out')
        got = text('run.out').split()
        if got != [str(x) for x in want]:
            i = next((i for i, (g, w) in enumerate(zip(got, want)) if g != str(w)), min(len(got), len(want)))
            return 'trace-' + b, f'rc={rc} first difference at {i}: got {got[max(0,i-4):i+4]} want {want[max(0,i-4):i+4]} (lengths {len(got)} {len(want)})'
        if rc != 0: return 'run-' + b, f'rc={rc} ' + (text('vg.out')[:800] if valgrind else '')
    return 'ok', ''

def one(job):
    seed, valgrind = job
    try: v, d = run(seed, valgrind)
    except Exception as e: v, d = 'fuzzer-error', repr(e)
    return seed, v, d

def main():
    p = argparse.ArgumentParser(); p.add_argument('--seeds'); p.add_argument('--show', type=int); p.add_argument('--one', type=int)
    p.add_argument('--out', default=os.path.join(WORK, 'out')); p.add_argument('--no-valgrind', action='store_true')
    p.add_argument('--jobs', type=int, default=4); a = p.parse_args()
    if a.show is not None:
        body = make(a.show); print(source(body)); print('# want', expected(body)); return
    if a.one is not None:
        v, d = run(a.one, not a.no_valgrind); print(a.one, v, d); return
    lo, hi = map(int, a.seeds.split('..')); tally = collections.Counter(); os.makedirs(a.out, exist_ok=True)
    with multiprocessing.Pool(min(a.jobs, 4)) as pool:
      for s, v, d in pool.imap(one, ((s, not a.no_valgrind) for s in range(lo, hi))):
        tally[v] += 1
        if v not in ('ok', 'skip'):
            kind = v.replace(' ', '_'); os.makedirs(os.path.join(a.out, kind), exist_ok=True)
            open(os.path.join(a.out, kind, f'{s}.act'), 'w').write(source(make(s))); open(os.path.join(a.out, kind, f'{s}.log'), 'w').write(d + '\n')
            if not v.startswith('reject'): print(s, v, d.replace('\n', ' ')[:300], flush=True)
        if (s + 1 - lo) % 50 == 0: print('...', s + 1 - lo, dict(tally), flush=True)
    print('total', dict(tally))
    if any(v not in ('ok', 'skip') and not v.startswith('reject') for v in tally): sys.exit(1)

sys.setrecursionlimit(5000)
if __name__ == '__main__': main()
