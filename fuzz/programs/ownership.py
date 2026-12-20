#!/usr/bin/env python3
"""Differential ownership fuzzer for the Actus compiler.

usage: ownership.py [--seeds A..B] [--jobs 1|2] [--no-valgrind] [--out DIR] [--stop-after SECONDS]
       ownership.py --show SEED        print the Actus program of a seed (model and trace on stderr)
       ownership.py --one SEED         run one seed and print its verdict
       ownership.py --file X.act       run the oracle (balance, back ends, valgrind) on a file
  ACTUS=/path/to/actus selects the compiler (default: actus on PATH), WORK=/path its work
  directory (default: actus-fuzz-ownership in the temporary directory); NOBOX=1 generates programs without Boxed;
  NOVIEWS=1 generates programs without views that live on;
  FOCUS=Large,OL,.. draws the main types of a program from this list (names of T below).

Each program is generated together with a Python model that predicts every value it prints.
Oracles: (1) check accepts => both builds succeed; (2) both back ends print the same and exit
with the same code; (3) values printed equal the model's; (4) every `Node`/`Guard` id that was
created is dropped exactly once; (5) valgrind is clean.
A failure is kept as OUT/<kind>/<seed>.act with a .log beside it.
"""
import argparse, collections, concurrent.futures as cf, os, random, re, shutil, subprocess, sys, tempfile, time
from typing import Any

ACTUS = os.environ.get('ACTUS') or shutil.which('actus') or 'actus'
WORK = os.environ.get('WORK') or os.path.join(tempfile.gettempdir(), 'actus-fuzz-ownership')
MANIFEST = '[package]\nname = "t"\nversion = "0.1.0"\nedition = "alpha"\nentry = "main"\n\n[build]\nruntime = "std"\n'
NOBOX = bool(os.environ.get('NOBOX'))
NOVIEWS = bool(os.environ.get('NOVIEWS'))
ERRN = 'Fail' if NOBOX else 'BoxedError'
M = 9973

# ------------------------------------------------------------------ types: name -> (actus, kind, data)
T = {}
def t(name, act, kind, data=None): T[name] = (act, kind, data)
t('Node', 'Node', 'node')
t('Buf', 'Buffer', 'buf')
t('Pair', 'Pair', 'struct', [('node', 'Node'), ('bytes', 'Buf'), ('n', 'Int')])
t('Guard', 'Guard', 'guard', [('pair', 'Pair'), ('id', 'Int')])
t('ON', 'Option[Node]', 'opt', 'Node')
t('OB', 'Option[Buffer]', 'opt', 'Buf')
t('OP', 'Option[Pair]', 'opt', 'Pair')
t('OON', 'Option[Option[Node]]', 'opt', 'ON')
t('RN', 'Result[Node, Buffer]', 'res', ('Node', 'Buf'))
t('RPN', 'Result[Pair, Node]', 'res', ('Pair', 'Node'))
t('Cell', 'Cell', 'struct', [('o', 'ON'), ('n', 'Int')])
t('A3', 'Array[Option[Node], 3]', 'arr', ('ON', 3))
t('AC', 'Array[Cell, 2]', 'arr', ('Cell', 2))
t('SN', 'Store[Node]', 'struct', [('value', 'Node'), ('n', 'Int')])
t('SON', 'Store[Option[Node]]', 'struct', [('value', 'ON'), ('n', 'Int')])
t('SB', 'Store[Buffer]', 'struct', [('value', 'Buf'), ('n', 'Int')])
t('Mix', 'Mix', 'struct', [('o', 'ON'), ('pair', 'Pair'), ('e', 'EBN'), ('a', 'A3'), ('n', 'Int')])
t('Large', 'Large', 'struct', [('pad', 'Pad'), ('node', 'Node'), ('o', 'ON'), ('pair', 'Pair'), ('n', 'Int')])
t('EBN', 'Either[Buffer, Node]', 'enum', [('Neither', None), ('Right', 'Node'), ('Left', 'Buf')])
t('EPN', 'Either[Pair, Option[Node]]', 'enum', [('Neither', None), ('Right', 'ON'), ('Left', 'Pair')])
t('OL', 'Option[Large]', 'opt', 'Large')
t('BP', 'Boxed[Pair]', 'box', 'Pair')
t('BL', 'Boxed[Large]', 'box', 'Large')
t('BA', 'Boxed[Array[Option[Node], 3]]', 'box', 'A3')
t('BG', 'Boxed[Guard]', 'box', 'Guard')
t('BM', 'Boxed[Mix]', 'box', 'Mix')
t('BS', 'Boxed[Store[Node]]', 'box', 'SN')
t('OBP', 'Option[Boxed[Pair]]', 'opt', 'BP')
t('RBP', 'Result[Boxed[Pair], Node]', 'res', ('BP', 'Node'))
t('SBP', 'Store[Boxed[Pair]]', 'struct', [('value', 'BP'), ('n', 'Int')])
t('AB', 'Array[Option[Boxed[Pair]], 2]', 'arr', ('OBP', 2))
t('Kind', 'Kind', 'enum', [('One', 'Node'), ('Two', 'OB'), ('Three', 'BP'), ('Four', 'OBP'), ('Zero', None)])
t('Deep', 'Deep', 'struct', [('b', 'BP'), ('o', 'OBP'), ('k', 'Kind'), ('a', 'A3'), ('n', 'Int')])
t('BD', 'Boxed[Deep]', 'box', 'Deep')

def kids(n):
    act, k, d = T[n]
    if k in ('struct', 'guard'): return [x for _, x in d if x not in ('Int', 'Pad')]
    if k in ('opt', 'box'): return [d]
    if k == 'res': return list(d)
    if k == 'arr': return [d[0]]
    if k == 'enum': return [x for _, x in d if x]
    return []
def needs_box(n): return T[n][1] == 'box' or any(needs_box(k) for k in kids(n))
BOX = {n: needs_box(n) for n in T}
NAMES = [n for n in T if not (NOBOX and BOX[n])]

t('Flag', 'Flag', 'flag')
t('OF', 'Option[Flag]', 'opt', 'Flag')
t('Fl', 'Fl', 'struct', [('f', 'Flag'), ('e', 'EFN'), ('n', 'Int')])
t('EFN', 'Either[Flag, Fl0]', 'enum', [('Neither', None), ('Right', 'Fl0'), ('Left', 'Flag')])
t('Fl0', 'Fl0', 'struct', [('f', 'Flag'), ('n', 'Int')])
t('BF', 'Boxed[Fl]', 'box', 'Fl')
t('AF', 'Array[Option[Flag], 3]', 'arr', ('OF', 3))
BOX = {n: needs_box(n) for n in T}
NAMES = [n for n in T if not (NOBOX and BOX[n])]

# ------------------------------------------------------------------ prelude
BASE_TYPES = '''struct Node { erg id: Int, erg bytes: Buffer, }
struct Pair { erg node: Node, erg bytes: Buffer, n: Int, }
struct Guard { erg pair: Pair, id: Int, }
struct Cell { erg o: Option[Node], n: Int, }
struct Store[T] { erg value: T, n: Int, }
enum Either[A, B] { Neither, Right(B), Left(A), }
struct Mix { erg o: Option[Node], erg pair: Pair, erg e: Either[Buffer, Node], erg a: Array[Option[Node], 3], n: Int, }
struct Large { pad: Array[u8, 70000], erg node: Node, erg o: Option[Node], erg pair: Pair, n: Int, }
enum Flag { Off(Int), On(Int), }
struct Fl0 { erg f: Flag, n: Int, }
struct Fl { erg f: Flag, erg e: Either[Flag, Fl0], n: Int, }
perform Drop for Flag { verb drop(ins self: Flag) { println(int: 0 - case abs self { Flag.Off(x) => x, Flag.On(x) => x, }); } }
role Weigh { verb weigh(abs self: Self) -> Int; verb heavy(abs self: Self) -> Int; }
role Grow { verb grow(ins self: Self); }
role Tell { verb tell(abs self: Self) -> Int; }
struct Kept[T] { abs v: T, n: Int, }
perform Weigh for Pair { verb heavy(abs self: Pair) -> Int { return 3; } verb weigh(abs self: Pair) -> Int { return show_Pair(v: abs self); } }
perform Grow for Pair { verb grow(ins self: Pair) { self.n += 1; } }
verb read(abs thing: dynamic Weigh) -> Int { return weigh(self: abs thing) + heavy(self: abs thing); }
verb raise[T: Grow](ins v: T) { grow(self: ins v); grow(self: ins v); }'''
BOX_TYPES = '''enum Kind { One(Node), Two(Option[Buffer]), Three(Boxed[Pair]), Four(Option[Boxed[Pair]]), Zero, }
struct Deep { erg b: Boxed[Pair], erg o: Option[Boxed[Pair]], erg k: Kind, erg a: Array[Option[Node], 3], n: Int, }'''
BASE_VERBS = '''perform Drop for Node { verb drop(ins self: Node) { println(int: 0 - self.id - 0 * (self.bytes[0] as Int)); } }
perform Drop for Guard { verb drop(ins self: Guard) { println(int: 0 - self.id - 0 * (self.pair.node.id + (self.pair.bytes[0] as Int))); } }
verb same[T](dat v: T) -> T { return v; }
verb pick[T](dat a: T, dat b: T, erg first: Bool) -> T { return if first { a } else { b }; }
verb repl[T](ins at: T, dat v: T) { at = v; }
verb opened[T](dat s: Store[T]) -> T { return s.value; }
verb sees[T](abs v: T) -> abs T { return v; }
verb kept[T](abs v: T) -> Kept[T] { return Kept[T] { v: v, n: 1, }; }
verb told[T: Tell](abs v: T) -> Int { return tell(self: abs v); }
verb both[A: Tell, B: Tell](abs a: A, abs b: B) -> Int { return tell(self: abs a) * 2 + told(v: abs b); }
verb through[T: Tell](abs v: T) -> Int { erg k = kept(v: abs v); return told(v: abs k.v); }
verb bump(ins x: Int) -> Int { x += 1; return x + 0; }
verb tick(ins c: Int, erg bad: Int) -> Result[Int, ERR] { c += 1; if c == bad { return Err(ERR.AllocationFailure); } return Ok(c + 0); }
verb gid(ins c: Int) -> Int { c += 1; println(int: 100000 + c); return c + 0; }
verb new_Buf(ins c: Int) -> Buffer { c += 1; erg b = Buffer[4]; b[0] = (c % 200) as u8; return b; }
verb new_Flag(ins c: Int) -> Flag { c += 1; println(int: 100000 + c); if c % 2 == 0 { return Flag.Off(c + 0); } return Flag.On(c + 0); }
verb new_Node(ins c: Int) -> Node { erg b = new_Buf(c: ins c); println(int: 100000 + c); return Node { id: c + 0, bytes: b, }; }'''
EFF = 'meta effect("allocation")\n'

def show_body(n):
    act, k, d = T[n]
    if k == 'flag': return 'return case abs v { Flag.Off(x) => x % 9973, Flag.On(x) => (x * 2) % 9973, };'
    if k == 'node': return 'return (v.id + (v.bytes[0] as Int)) % 9973;'
    if k == 'buf': return 'return v[0] as Int;'
    if k in ('struct', 'guard'):
        parts = [f'v.{f} * {i+2}' if ft == 'Int' else f'show_{ft}(v: abs v.{f}) * {i+2}'
                 for i, (f, ft) in enumerate(d) if ft != 'Pad']
        return 'return (' + ' + '.join(parts) + ') % 9973;'
    if k == 'opt':
        return f'return case abs v {{ Option.Some(x) => (show_{d}(v: abs x) * 2 + 3) % 9973, Option.None => 1, }};'
    if k == 'res':
        return f'return case abs v {{ Result.Ok(x) => (show_{d[0]}(v: abs x) * 3 + 1) % 9973, Result.Err(e) => (show_{d[1]}(v: abs e) * 4 + 5) % 9973, }};'
    if k == 'enum':
        b = act.split('[')[0]
        arms = [f'{b}.{vn}(x) => (show_{vt}(v: abs x) * {i+2} + {i}) % 9973' if vt else f'{b}.{vn} => {i+7}' for i, (vn, vt) in enumerate(d)]
        return 'return case abs v { ' + ', '.join(arms) + ', };'
    if k == 'arr':
        return f'erg s = 0; for erg i in v {{ s += show_{d[0]}(v: abs v[i]) * (1 + (i as Int)); }} return s % 9973;'
    if k == 'box': return f'return (peek_{n}(v: abs v) * 5 + 2) % 9973;'

def lit(n, part):
    act, k, d = T[n]
    if k == 'arr': return f'{act}()'
    fs = ['id: gid(c: ins c)' if k == 'guard' and f == 'id' else f'{f}: {part(ft)}' for f, ft in d]
    return f'{act} {{ {", ".join(fs)}, }}'

def ctor_body(n, part, ok):
    act, k, d = T[n]
    w = (lambda e: f'Ok({e})') if ok else (lambda e: e)
    if k in ('struct', 'guard'): return f'return {w(lit(n, part))};'
    if k == 'opt':
        return f'c += 1; if c % 4 == 0 {{ return {w(act + ".None")}; }} return {w(f"{act}.Some({part(d)})")};'
    if k == 'res':
        return f'c += 1; if c % 3 == 0 {{ return {w(f"{act}.Err({part(d[1])})")}; }} return {w(f"{act}.Ok({part(d[0])})")};'
    if k == 'enum':
        s = 'c += 1; '
        for i, (vn, vt) in enumerate(d):
            e = w(f'{act}.{vn}' + (f'({part(vt)})' if vt else ''))
            s += f'if c % {len(d)} == {i} {{ return {e}; }} ' if i < len(d) - 1 else f'return {e};'
        return s
    if k == 'arr':
        el, size = d
        s = f'erg a = {act}(); '
        for i in range(min(size, 2)):
            s += f'a[{i}].o = {part("ON")}; ' if el == 'Cell' and i == 1 else f'a[{i}] = {part(el)}; '
        return s + f'return {w("a")};'

def poke_body(n):
    act, k, d = T[n]
    if k in ('node', 'buf', 'flag'): return f'v = new_{n}(c: ins c);'
    if k in ('struct', 'guard'):
        s = ''
        for f, ft in d:
            if ft == 'Int':
                if k != 'guard': s += f' v.{f} += 1;'
            elif ft != 'Pad' and not BOX[ft]: return s + f' v.{f} = new_{ft}(c: ins c);'
        return s
    if k == 'arr': return '' if BOX[d[0]] else f'v[1] = new_{d[0]}(c: ins c);'
    if k == 'box': return f'poke_{d}(v: ins v, c: ins c);'
    return '' if BOX[n] else f'v = new_{n}(c: ins c);'

def prelude(use):
    o = [] if NOBOX else ['import { open std::boxed, };']
    o += [BASE_TYPES, 'enum Fail { AllocationFailure, }' if NOBOX else BOX_TYPES, BASE_VERBS]
    for n in use:
        act, k, d = T[n]
        def base(ft): return 'c % 50' if ft == 'Int' else 'Array[u8, 70000]()' if ft == 'Pad' else None
        new = lambda ft: base(ft) or f'new_{ft}(c: ins c)'
        mk = lambda ft: base(ft) or f'mk_{ft}(c: ins c, bad: bad)?'
        if k == 'box': o.append(f'verb peek_{n}(abs v: {T[d][0]}) -> Int {{ return show_{d}(v: abs v); }}')
        o.append(f'verb show_{n}(abs v: {act}) -> Int {{ {show_body(n)} }}')
        if k != 'box' and not NOVIEWS:
            o.append(f'struct H_{n} {{ abs v: {act}, n: Int, }}')
            o.append(f'verb id_{n}(abs v: {act}) -> abs {act} {{ return v; }}')
            o.append(f'verb hold_{n}(abs v: {act}) -> H_{n} {{ return H_{n} {{ v: v, n: 1, }}; }}')
            if k in ('struct', 'guard'):
                o.append(f'perform Tell for {act} {{ verb tell(abs self: {act}) -> Int {{ return show_{n}(v: abs self) + 1; }} }}')
            o.append(f'verb thru_{n}(ins v: {act}, ins c: Int) -> Int {{ erg s = 0; {{ abs w = ref v; s = show_{n}(v: abs w); }} poke_{n}(v: ins v, c: ins c); abs z = ref id_{n}(v: abs v); return (s * 3 + show_{n}(v: abs z)) % 9973; }}')
            o.append(f'verb opt_{n}(abs v: {act}) -> Option[abs {act}] {{ return Option[abs {act}].Some(v); }}')
        o.append(f'verb eat_{n}(dat v: {act}) -> Int {{ return show_{n}(v: abs v); }}')
        if not BOX[n] and k not in ('node', 'buf', 'flag'):
            o.append(f'verb new_{n}(ins c: Int) -> {act} {{ {ctor_body(n, new, False)} }}')
        if k in ('node', 'buf', 'flag'): b = f'return Ok(new_{n}(c: ins c));'
        elif k == 'box':
            fs = [ft for _, ft in T[d][2] if ft not in ('Int', 'Pad')] if T[d][1] in ('struct', 'guard') else []
            b = ''.join(f'erg f{i} = {mk(ft)}; ' for i, ft in enumerate(fs)); left = [f'f{i}' for i in range(len(fs))]
            b += f'return box(value: dat {lit(d, lambda ft: base(ft) or left.pop(0))});'
        else: b = ctor_body(n, mk, True)
        o.append(f'{EFF}verb mk_{n}(ins c: Int, erg bad: Int) -> Result[{act}, ERR] {{ erg t = tick(c: ins c, bad: bad)?; {b} }}')
        o.append(f'verb poke_{n}(ins v: {act}, ins c: Int) {{ c += 1; {poke_body(n)} }}')
    return '\n'.join(o).replace('ERR', ERRN)

# ------------------------------------------------------------------ model runtime
class Try(Exception): pass
class Model:
    def __init__(self): self.c = 0; self.out = []
    def say(self, v):
        self.out.append(v)
        if len(self.out) > 20000: raise RuntimeError('the model does not end')
    def tick(self, bad):
        self.c += 1
        if self.c == bad: raise Try()
    def gid(self): self.c += 1; self.say(100000 + self.c); return self.c
    def new(self, n, bad=None) -> Any:
        """`bad` None: the infallible constructor."""
        act, k, d = T[n]
        if bad is not None: self.tick(bad)
        sub = lambda x: self.new(x, bad)
        if k == 'buf': self.c += 1; return ['B', self.c % 200]
        if k == 'node': self.c += 1; self.say(100000 + self.c); return {'id': self.c, 'bytes': ['B', self.c % 200]}
        if k == 'flag': self.c += 1; self.say(100000 + self.c); return ['Off' if self.c % 2 == 0 else 'On', self.c]
        if k == 'box': return {'*': self.lit(d, sub)}
        if k in ('struct', 'guard'): return self.lit(n, sub)
        if k == 'arr':
            r = self.zero(n); el, size = d
            for i in range(min(size, 2)):
                if el == 'Cell' and i == 1: r[i]['o'] = sub('ON')
                else: r[i] = sub(el)
            return r
        self.c += 1
        if k == 'opt': return ['None'] if self.c % 4 == 0 else ['Some', sub(d)]
        if k == 'res': return ['Err', sub(d[1])] if self.c % 3 == 0 else ['Ok', sub(d[0])]
        vn, vt = d[self.c % len(d)]
        return [vn, sub(vt)] if vt else [vn]
    def zero(self, n) -> Any:
        act, k, d = T[n]
        if k == 'arr': return [self.zero(d[0]) for _ in range(d[1])]
        if k == 'opt': return ['None']
        return {f: 0 if ft == 'Int' else None if ft == 'Pad' else self.zero(ft) for f, ft in d}
    def lit(self, n, sub) -> Any:
        act, k, d = T[n]
        if k == 'arr': return self.zero(n)
        r = {}
        for f, ft in d:
            if k == 'guard' and f == 'id': r[f] = self.gid()
            elif ft == 'Int': r[f] = self.c % 50
            elif ft != 'Pad': r[f] = sub(ft)
        return r
    def show(self, n, v: Any) -> int:
        act, k, d = T[n]; s = self.show
        if k == 'flag': return v[1] % M if v[0] == 'Off' else v[1] * 2 % M
        if k == 'node': return (v['id'] + v['bytes'][1]) % M
        if k == 'buf': return v[1]
        if k in ('struct', 'guard'):
            return sum((v[f] if ft == 'Int' else s(ft, v[f])) * (i + 2) for i, (f, ft) in enumerate(d) if ft != 'Pad') % M
        if k == 'opt': return (s(d, v[1]) * 2 + 3) % M if v[0] == 'Some' else 1
        if k == 'res': return (s(d[0], v[1]) * 3 + 1) % M if v[0] == 'Ok' else (s(d[1], v[1]) * 4 + 5) % M
        if k == 'enum':
            for i, (vn, vt) in enumerate(d):
                if v[0] == vn: return (s(vt, v[1]) * (i + 2) + i) % M if vt else i + 7
        if k == 'arr': return sum(s(d[0], x) * (1 + i) for i, x in enumerate(v)) % M
        if k == 'box': return (s(d, v['*']) * 5 + 2) % M
        raise ValueError(f'the model cannot show a value of kind {k}')
    def poke(self, n, cont, key):
        act, k, d = T[n]; self.c += 1; v = cont[key]
        if k in ('node', 'buf', 'flag'): cont[key] = self.new(n)
        elif k in ('struct', 'guard'):
            for f, ft in d:
                if ft == 'Int':
                    if k != 'guard': v[f] += 1
                elif ft != 'Pad' and not BOX[ft]: v[f] = self.new(ft); break
        elif k == 'arr':
            if not BOX[d[0]]: v[1] = self.new(d[0])
        elif k == 'box': self.poke(d, v, '*')
        elif not BOX[n]: cont[key] = self.new(n)

# ------------------------------------------------------------------ generator
class Skip(Exception): pass
FOCUS = [n for n in os.environ.get('FOCUS', '').split(',') if n] or NAMES
class Var:
    def __init__(self, name, ty, py, role):
        self.name, self.ty, self.py, self.role, self.lent = name, ty, py, role, role == 'ins'

class Gen:
    def __init__(self, seed):
        self.r = r = random.Random(seed); self.uid = 0; self.verbs = []
        base = r.sample(FOCUS, min(len(FOCUS), r.randint(2, 4)))
        if r.random() < .6: base += [n for n in ('ON', 'BP', 'OBP', 'A3', 'Pair', 'Kind') if n in NAMES and r.random() < .4]
        use = set(base) | {'Node', 'Buf', 'Pair'}; todo = list(use)
        while todo:
            for k in kids(todo.pop()):
                if k not in use: use.add(k); todo.append(k)
        self.types = [n for n in NAMES if n in use]
        self.pre = base + [r.choice(self.types)]
    def new(self, p): self.uid += 1; return f'{p}{self.uid}'
    def a(self, s): self.A.append('    ' * self.ia + s)
    def p(self, s): self.P.append('    ' * self.ip + s)
    def bind(self, py): x = self.new('t'); self.p(f'{x} = {py}'); return x

    # ---- places
    def live(self, v, path=()):
        return not any(m[:len(path)] == path or path[:len(m)] == m for m in self.moved[v.name])
    def places(self, pred, mode, contents=True):
        res = []
        def may(v, owned): return mode == 'abs' or (mode == 'ins' and v.role in ('erg', 'ins')) or (mode == 'dat' and owned)
        def walk(v, path, ty, act, py, owned):
            if any(path[:len(m)] == m for m in self.moved[v.name]): return
            live = self.live(v, path) and not (mode == 'ins' and self.moved[v.name])
            if live and pred(ty) and may(v, owned): res.append((v, path, ty, act, py))
            _, k, d = T[ty]
            if len(path) > 3: return
            if k == 'box':
                py = py + ['*']
                if live and contents and mode in ('abs', 'ins') and pred(d) and may(v, owned): res.append((v, path, d, act, py))
                _, k, d = T[d]
            if k == 'struct':
                for f, ft in d:
                    if ft not in ('Int', 'Pad'): walk(v, path + (f,), ft, f'{act}.{f}', py + [f], owned)
            elif k == 'arr':
                i = self.r.randrange(d[1])
                walk(v, path + (('#', i),), d[0], f'{act}[{i}]', py + [i], False)
        for v in self.vars: walk(v, (), v.ty, v.name, [], v.role == 'erg')
        return res
    def pyref(self, v, py): return v.py + ''.join(f'[{k!r}]' for k in py)
    def pycont(self, v, py):
        if py: return self.pyref(v, py[:-1]), repr(py[-1])
        m = re.match(r'^(.*)\[([^\[\]]*)\]$', v.py)
        if m is None: raise ValueError(f'not a path of a container: {v.py}')
        return m.group(1), m.group(2)
    def path_info(self, v, path):
        ty, act, py = v.ty, v.name, []
        for k in path:
            _, kind, d = T[ty]
            if kind == 'box': py.append('*'); ty = d; _, kind, d = T[ty]
            if isinstance(k, tuple): act += f'[{k[1]}]'; py.append(k[1]); ty = d[0]
            else: act += f'.{k}'; py.append(k); ty = dict(d)[k]
        return ty, act, py
    def declare(self, name, ty, role='erg'):
        v = Var(name, ty, f"F['{name}']", role); self.vars.append(v); self.moved[name] = set(); return v

    noq = 0
    ngen = 0
    def g(self, f):
        """an argument of a generic verb: no `?` and no generic call in it (E1023)"""
        self.ngen += 1
        try: return self.q(f)
        finally: self.ngen -= 1
    def q(self, f):
        """an argument: no `?` in it (E1010, E1016)"""
        self.noq += 1
        try: return f()
        finally: self.noq -= 1
    # ---- expressions: (actus text, python expression)
    def plain(self, ty):
        if self.noq:
            if BOX[ty]: raise Skip()
            return f'new_{ty}(c: ins c)', self.bind(f'W.new({ty!r})')
        if BOX[ty] or self.r.random() < .4: return f'mk_{ty}(c: ins c, bad: bad)?', self.bind(f'W.new({ty!r}, bad)')
        return f'new_{ty}(c: ins c)', self.bind(f'W.new({ty!r})')
    def fresh(self, ty, d=0):
        r = self.r; act, k, dd = T[ty]; x = r.random()
        if d < 3 and x < .4:
            if k in ('struct', 'guard'): return self.literal(ty, d)
            if k == 'box' and not self.noq:
                a, p = self.q(lambda: self.literal(dd, d)); return f'box(value: dat {a})?', self.bind("{'*': %s}" % p)
            if k == 'opt':
                if r.random() < .25: return f'{act}.None', "['None']"
                a, p = self.expr(dd, d + 1); return f'{act}.Some({a})', f"['Some', {p}]"
            if k == 'res':
                i = r.randrange(2); vn = ('Ok', 'Err')[i]; a, p = self.expr(dd[i], d + 1)
                return f'{act}.{vn}({a})', f"['{vn}', {p}]"
            if k == 'enum':
                vn, vt = r.choice(dd)
                if not vt: return f'{act}.{vn}', f"['{vn}']"
                a, p = self.expr(vt, d + 1); return f'{act}.{vn}({a})', f"['{vn}', {p}]"
        if x < .55 and d < 2 and not self.ngen:
            i = r.randrange(4)
            if i == 0: a, p = self.g(lambda: self.expr(ty, d + 1)); return f'same(v: dat {a})', p
            if i == 1:
                a, p = self.g(lambda: self.expr(ty, d + 1)); p = self.bind(p); b, q = self.g(lambda: self.fresh(ty, d + 1)); q = self.bind(q)
                ca, cp = self.cond(); return f'pick(a: dat {a}, b: dat {b}, first: {ca})', f'({p} if {cp} else {q})'
            st = [s for s in self.types if T[s][0] == f'Store[{act}]']
            if i == 2 and st:
                a, p = self.g(lambda: self.expr(st[0], d + 1)); return f'opened(s: dat {a})', self.bind(f"{self.bind(p)}['value']")
            if i == 3 and d == 0 and not self.noq: return self.cond_value(ty)
        gs = [g for g in self.verbs if g['ret'] == ty]
        if gs and x < .75 and d < 2 and not self.noq: return self.call(r.choice(gs), d)
        return self.plain(ty)
    def literal(self, ty, d):
        act, k, dd = T[ty]
        if k == 'arr': return f'{act}()', f'W.zero({ty!r})'
        fs, ps = [], []
        for f, ft in dd:
            if ft == 'Pad': fs.append(f'{f}: Array[u8, 70000]()'); continue
            if k == 'guard' and f == 'id': a, p = 'gid(c: ins c)', 'W.gid()'
            elif ft == 'Int': a, p = 'c % 50', 'W.c % 50'
            else: a, p = self.expr(ft, d + 1)
            fs.append(f'{f}: {a}'); ps.append(f"'{f}': {self.bind(p)}")
        return f'{act} {{ {", ".join(fs)}, }}', '{' + ', '.join(ps) + '}'
    def expr(self, ty, d=0):
        if self.r.random() < (.45 if d == 0 else .3):
            c = self.places(lambda x: x == ty, 'dat')
            if c:
                v, path, _, act, py = self.r.choice(c); self.moved[v.name].add(path)
                return act, self.bind(self.pyref(v, py))
        return self.fresh(ty, d)
    def call(self, g, d):
        args, pargs, lent = [], [], []
        for pn, pt, role in g['params']:
            if role == 'dat':
                cs = self.places(lambda x: x == pt, 'dat')
                if not cs: raise Skip()
                v, path, _, a, py = self.r.choice(cs); self.moved[v.name].add(path); p = self.pyref(v, py); args.append(f'{pn}: dat {a}'); pargs.append(self.bind(p)); continue
            c = [x for x in self.places(lambda x: x == pt, role) if x[0].name not in lent]
            if not c: raise Skip()
            v, path, _, act, py = self.r.choice(c); lent.append(v.name); args.append(f'{pn}: {role} {act}')
            if role == 'abs': pargs.append(self.pyref(v, py))
            else: pargs += list(self.pycont(v, py))
        return f"{g['name']}({', '.join(args + ['c: ins c', 'bad: bad'])})?", self.bind(f"{g['name']}({', '.join(pargs + ['bad'])})")
    def cond(self):
        r = self.r; m = r.randint(2, 4); q = r.randrange(m)
        if self.sc and r.random() < .7:
            n = r.choice(self.sc); return f'{n} % {m} == {q}', f"(F['{n}'] % {m} == {q})"
        return f'c % {m} == {q}', f'(W.c % {m} == {q})'
    def cond_value(self, ty):
        r = self.r; x = self.new('t'); outer = [v.name for v in self.vars]
        kind = r.choice(['if', 'if', 'case'])
        if kind == 'case':
            s = r.choice(self.sc or ['c']); sp = 'W.c' if s == 'c' else f"F['{s}']"
            heads = ['0', '1', '_'][r.randrange(2):]; self.p(f'{x}s = {sp}')
        else: heads = ['', '']; ca, cp = self.cond()
        target = None; arms = []
        for h in heads:
            def g():
                for _ in range(r.randrange(3) if r.random() < .6 else 0): self.stmt(simple=True)
                if self.div: raise Skip()
                if target is not None: self.fix(target)
                locs = [v for v in self.vars if v.name not in outer and v.ty == ty and self.live(v) and v.role == 'erg']
                if locs and r.random() < .6: v = locs[0]; self.moved[v.name].add(()); e = (v.name, v.py)
                elif target is None and r.random() < .5: e = self.expr(ty, 1)
                else: e = self.fresh(ty, 1)
                if target is None: self.norm(outer)
                elif any(self.moved[n] != target[n] for n in outer): raise Skip()
                self.p(f'{x} = {e[1]}')
                return e[0]
            A, P, mv, div, e = self.sub(g)
            if target is None: target = {n: set(mv[n]) for n in outer}
            arms.append((h, A, P, e))
        if target is None: raise Skip()
        self.moved.update(target)
        i0, i1 = '    ' * self.ia, '    ' * (self.ia + 1)
        if kind == 'if':
            (_, A0, P0, e0), (_, A1, P1, e1) = arms
            txt = '\n'.join([f'if {ca} {{'] + A0 + [i1 + e0, i0 + '} else {'] + A1 + [i1 + e1, i0 + '}'])
            self.p(f'if {cp}:'); self.P += P0; self.p('else:'); self.P += P1
        else:
            txt = f'case {s} {{\n'
            for i, (h, A, P, e) in enumerate(arms):
                txt += '\n'.join([f'{i1}{h} => {{'] + A + [i1 + e + ';', i1 + '},\n']) if A else f'{i1}{h} => {e},\n'
                self.p(f"{'if' if i == 0 else 'elif'} {x}s == {h}:" if h != '_' else 'else:'); self.P += P
            txt += i0 + '}'
        return txt, x

    # ---- blocks and ownership states
    def sub(self, f):
        """runs f in a buffer of its own -> (A, P, state, diverged, result); restores the outer state"""
        A, P, mv, nv, ns = self.A, self.P, {k: set(x) for k, x in self.moved.items()}, len(self.vars), len(self.sc)
        self.A, self.P, self.div = [], [], False; self.ia += 1; self.ip += 1; self.depth += 1
        try:
            rv = f(); return self.A, self.P, self.moved, self.div, rv
        finally:
            self.A, self.P = A, P; self.ia -= 1; self.ip -= 1; self.depth -= 1; self.div = False
            self.vars = self.vars[:nv]; self.sc = self.sc[:ns]; self.moved = mv
    def norm(self, names):
        for n in names:
            s = self.moved[n]; self.moved[n] = {m for m in s if not any(m != x and m[:len(x)] == x for x in s)}
    def revive(self, v, path):
        ty, act, py = self.path_info(v, path); a, p = self.plain(ty)
        self.a(f'{act} = {a};'); self.p(f'{self.pyref(v, py)} = {p}')
        self.moved[v.name] = {m for m in self.moved[v.name] if m[:len(path)] != path}
    def consume(self, v, path):
        ty, act, py = self.path_info(v, path)
        for m in [m for m in self.moved[v.name] if m[:len(path)] == path and m != path]: self.revive(v, m)
        self.a(f'println(int: eat_{ty}(v: dat {act}));'); self.p(f'W.say(W.show({ty!r}, {self.pyref(v, py)}))')
        self.moved[v.name].add(path)
    def fix(self, target):
        for v in list(self.vars):
            if v.name not in target: continue
            self.norm([v.name]); want = target[v.name]
            for m in sorted(self.moved[v.name] - want, key=lambda m: (len(m), str(m))):
                if not any(m[:len(w)] == w for w in want): self.revive(v, m)
            for w in sorted(want, key=str):
                if not any(w[:len(m)] == m for m in self.moved[v.name]): self.consume(v, w)
            self.norm([v.name])
            if self.moved[v.name] != want: raise Skip()
    def merge(self, branches):
        outer = [v.name for v in self.vars]; raw = []; target = None
        for f in branches:
            def g():
                f()
                if self.div: return
                if target is not None: self.fix(target)
                else: self.norm(outer)
            A, P, mv, div, _ = self.sub(g)
            if not div and target is None: target = {n: set(mv[n]) for n in outer}
            raw.append((A, P))
        if target is not None: self.moved.update(target)
        else: self.div = True
        return raw

    # ---- statements
    def stmt(self, simple=False):
        if self.div: return
        self.budget -= 1; r = self.r
        ops = [('look', 2), ('divval', 1), ('view', 1), ('arrloop', 1), ('decl', 5), ('assign', 5), ('fassign', 5), ('show', 4), ('eat', 3), ('poke', 3), ('drop', 2), ('repl', 1), ('scalar', 2), ('tryfail', 1)]
        if not simple and self.depth < 3 and self.budget > 0:
            ops += [('watch', 5)] * (not NOVIEWS)
            ops += [('tell', 3)] * (not NOVIEWS)
            ops += [('if', 4), ('for', 3), ('loop', 2), ('case', 4), ('block', 2), ('early', 1)] + [('jump', 3)] * bool(self.inloop)
        op = r.choices([o for o, _ in ops], [w for _, w in ops])[0]
        st = (len(self.A), len(self.P), {k: set(x) for k, x in self.moved.items()}, len(self.vars), len(self.sc), self.inloop, self.ent, self.canbreak)
        try: getattr(self, 's_' + op)()
        except Skip:
            del self.A[st[0]:], self.P[st[1]:]
            self.moved, self.vars, self.sc, self.div = st[2], self.vars[:st[3]], self.sc[:st[4]], False
            self.inloop, self.ent, self.canbreak = st[5:]
    def body(self, lo, hi):
        for _ in range(self.r.randint(lo, hi)):
            if not self.div: self.stmt()
    def s_decl(self):
        ty = self.r.choice(self.pre); a, p = self.expr(ty); n = self.new('x')
        ann = f': {T[ty][0]}' if self.r.random() < .2 else ''
        self.a(f'erg {n}{ann} = {a};'); v = self.declare(n, ty); self.p(f'{v.py} = {p}')
        if T[ty][1] in ('opt', 'res'): self.a(f'println(int: show_{ty}(v: abs {n}));'); self.p(f'W.say(W.show({ty!r}, {v.py}))')
    def s_assign(self):
        vs = [v for v in self.vars if v.role in ('erg', 'ins')]
        if not vs: return self.s_decl()
        v = self.r.choice(vs); a, p = self.expr(v.ty)
        if a == v.name: raise Skip()
        self.a(f'{v.name} = {a};'); self.p(f'{v.py} = {p}'); self.moved[v.name] = set()
    def s_fassign(self):
        c = [(v, m) for v in self.vars if v.role in ('erg', 'ins') for m in self.moved[v.name] if m] * 3
        c += [(x[0], x[1]) for x in self.places(lambda x: True, 'ins', False) if x[1]]
        if not c: return self.s_assign()
        v, path = self.r.choice(sorted(c, key=lambda x: (x[0].name, str(x[1])))); ty, act, py = self.path_info(v, path); a, p = self.expr(ty)
        if any(path[:len(m)] == m and m != path for m in self.moved[v.name]): raise Skip()
        self.a(f'{act} = {a};'); self.p(f'{self.pyref(v, py)} = {p}')
        self.moved[v.name] = {m for m in self.moved[v.name] if m[:len(path)] != path}
    def s_show(self):
        c = self.places(lambda x: True, 'abs')
        if not c: return self.s_decl()
        v, path, ty, act, py = self.r.choice(c)
        self.a(f'println(int: show_{ty}(v: abs {act}));'); self.p(f'W.say(W.show({ty!r}, {self.pyref(v, py)}))')
    def s_eat(self):
        c = self.places(lambda x: True, 'dat')
        if not c: return self.s_decl()
        v, path, *_ = self.r.choice(c); self.consume(v, path)
    def s_poke(self):
        c = self.places(lambda x: True, 'ins')
        if not c: return self.s_decl()
        v, path, ty, act, py = self.r.choice(c); cont, key = self.pycont(v, py)
        self.a(f'poke_{ty}(v: ins {act}, c: ins c);'); self.p(f'W.poke({ty!r}, {cont}, {key})')
    def s_repl(self):
        c = self.places(lambda x: True, 'ins', False)
        if not c: return self.s_decl()
        v, path, ty, act, py = self.r.choice(c); a, p = self.g(lambda: self.expr(ty, 1))
        if not self.live(v, path): raise Skip()
        self.a(f'repl(at: ins {act}, v: dat {a});'); self.p(f'{self.pyref(v, py)} = {p}')
    def s_drop(self):
        vs = [v for v in self.vars if v.role == 'erg' and () not in self.moved[v.name]]
        if not vs or self.depth > 0: return self.s_show()
        v = self.r.choice(vs); self.a(f'drop({v.name});'); self.moved[v.name] = {()}
    def s_scalar(self):
        r = self.r; own = [n for n in self.sc if n[0] == 'k']
        if not own or r.random() < .4:
            n = self.new('k'); q = r.randrange(5); self.a(f'erg {n} = {q};'); self.p(f"F['{n}'] = {q}"); self.sc.append(n); return
        n = r.choice(own); self.p(f"F['{n}'] += 1")
        if r.random() < .5: self.a(f'{n} += 1;')
        else: self.a(f'println(int: bump(x: ins {n}));'); self.p(f"W.say(F['{n}'])")
    def s_look(self):
        c = self.places(lambda x: x == 'Pair' or x == 'BP', self.r.choice(['abs', 'ins']), False)
        c = [x for x in c if x[0].role in ('erg', 'ins')] or []
        if not c: return self.s_show()
        v, path, ty, act, py = self.r.choice(c); py = py + ['*'] if ty == 'BP' else py; w = self.r.randrange(4)
        if w == 0: self.a(f'println(int: read(thing: abs {act}));'); self.p(f"W.say(W.show('Pair', {self.pyref(v, py)}) + 3)")
        elif w == 1: self.a(f'println(int: weigh(self: abs {act}));'); self.p(f"W.say(W.show('Pair', {self.pyref(v, py)}))")
        else:
            if self.moved[v.name]: raise Skip()
            self.a(f'grow(self: ins {act});' if w == 2 else f'raise(v: ins {act});'); self.p(f"{self.pyref(v, py)}['n'] += {1 if w == 2 else 2}")
    def s_divval(self):
        n = self.new('y'); ca, cp = self.cond(); w = self.r.choice(['ret', 'ret'] + (['continue'] + ['break'] * self.canbreak if self.inloop else []))
        ty = self.r.choice(self.pre); tmp = self.new('t')
        def f():
            if self.r.random() < .5: self.body(1, 2)
            if self.div: return
            if w == 'ret': self.ret()
            else: self.fix(self.ent); self.a(f'{w};'); self.p(w); self.div = True
        A, P, *_ = self.sub(f)
        def h():
            e = self.expr(ty, 1); self.p(f'{tmp} = {e[1]}'); return e[0]
        A2, P2, mv, _, e = self.sub(h); self.moved = mv
        i0 = '    ' * self.ia
        first = self.r.random() < .5
        bad, good = '\n'.join(A), '\n'.join(A2 + [i0 + '    ' + e])
        self.a(f'erg {n} = if {ca} {{\n' + (bad if first else good) + f'\n{i0}}} else {{\n' + (good if first else bad) + f'\n{i0}}};')
        self.p(f'if {cp}:'); self.P += (P if first else P2); self.p('    pass'); self.p('else:'); self.P += (P2 if first else P); self.p('    pass')
        v = self.declare(n, ty); self.p(f'{v.py} = {tmp}')
        if T[ty][1] in ('opt', 'res'): self.a(f'println(int: show_{ty}(v: abs {n}));'); self.p(f'W.say(W.show({ty!r}, {v.py}))')
    def s_view(self):
        c = [x for x in self.places(lambda x: T[x][1] not in ('arr',), 'abs', False) if x[1]]
        if not c: return self.s_show()
        v, path, ty, act, py = self.r.choice(c); n = self.new('w')
        self.a('{'); self.a(f'    abs {n} = ref {act};'); self.a(f'    println(int: show_{ty}(v: abs {n}));'); self.a('}')
        self.p(f'W.say(W.show({ty!r}, {self.pyref(v, py)}))')
    def s_tell(self):
        """generic verbs with a role bound, at one type or two, and views of what is lent"""
        r = self.r; way = r.randrange(6)
        if way == 5:
            c = self.places(lambda x: T[x][1] != 'box', 'ins', False)
            if not c: return self.s_show()
            v, path, ty, act, py = r.choice(c); cont, key = self.pycont(v, py); x = self.new('t')
            self.p(f'{x} = W.show({ty!r}, {self.pyref(v, py)})'); self.p(f'W.poke({ty!r}, {cont}, {key})')
            self.a(f'println(int: thru_{ty}(v: ins {act}, c: ins c));'); self.p(f'W.say(({x} * 3 + W.show({ty!r}, {cont}[{key}])) % {M})'); return
        c = self.places(lambda x: T[x][1] in ('struct', 'guard'), 'abs', False)
        if not c: return self.s_show()
        (v, _, ty, act, py), (v2, _, ty2, act2, py2) = r.choice(c), r.choice(c)
        one, two = f'(W.show({ty!r}, {self.pyref(v, py)}) + 1)', f'(W.show({ty2!r}, {self.pyref(v2, py2)}) + 1)'
        t, t2 = T[ty][0], T[ty2][0]
        call, want = [(f'told(v: abs {act})', one), (f'told[{t}](v: abs {act})', one), (f'both(b: abs {act2}, a: abs {act})', f'{one} * 2 + {two}'),
                      (f'both[{t}, {t2}](a: abs {act}, b: abs {act2})', f'{one} * 2 + {two}'), (f'through(v: abs {act})', one)][way]
        self.a(f'println(int: {call});'); self.p(f'W.say({want})')
    def s_watch(self):
        """a view that lives while other statements run; mostly its place is left alone, and check
        must reject the program when it is not"""
        r = self.r; contents = r.random() < .4
        c = self.places(lambda x: T[x][1] != 'box', 'abs', contents)
        if not c: return self.s_show()
        v, path, ty, act, py = r.choice(c); inside = self.path_info(v, path)[0] != ty
        ways = ['id', 'id'] + ([] if inside else ['ref', 'ref', 'gen', 'if', 'if'])
        if not v.lent: ways += ['hold', 'opt'] + ([] if inside else ['lit', 'some', 'loop', 'late'])
        way = r.choice(ways); n, x, y = self.new('w'), self.new('t'), self.new('y'); t = T[ty][0]; others = []
        if way == 'if':
            others = [o for o in self.places(lambda z: z == ty, 'abs', False)]
            o, _, _, act2, py2 = r.choice(others); ca, cp = self.cond(); others = [o]
        seen = {'hold': f'show_{ty}(v: abs {n}.v)', 'lit': f'show_{ty}(v: abs {n}.v)'}
        for w in ('opt', 'some', 'loop', 'late'): seen[w] = f'case abs {n} {{ Option.Some({y}) => show_{ty}(v: abs {y}), Option.None => 0, }}'
        freeze = r.random() < .9
        def f():
            self.a({'id': f'abs {n} = ref id_{ty}(v: abs {act});', 'ref': f'abs {n} = ref {act};', 'gen': f'abs {n} = ref sees(v: abs {act});',
                    'if': f'abs {n} = ref if {ca} {{ {act} }} else {{ {act2} }};' if way == 'if' else '',
                    'hold': f'erg {n} = hold_{ty}(v: abs {act});', 'lit': f'erg {n} = H_{ty} {{ v: {act}, n: 2, }};',
                    'opt': f'erg {n} = opt_{ty}(v: abs {act});', 'some': f'erg {n} = Option[abs {t}].Some({act});',
                    'loop': f'erg {n} = Option[abs {t}].None; for erg {x} in 0..2 {{ {n} = opt_{ty}(v: abs {act}); }}',
                    'late': f'erg {n} = Option[abs {t}].None; {{ {{ {n} = Option[abs {t}].Some({act}); }} }}'}[way])
            chosen = self.pyref(v, py)
            if way == 'if': self.p(f'{x} = {cp}'); chosen = f'({chosen} if {x} else {self.pyref(o, py2)})'
            held = [v] + others; old = [h.role for h in held]
            if freeze:
                for h in held: h.role = 'abs'
            try: self.body(0, 3)
            finally:
                for h, role in zip(held, old): h.role = role
            if not self.div:
                self.a(f"println(int: {seen.get(way, f'show_{ty}(v: abs {n})')});"); self.p(f'W.say(W.show({ty!r}, {chosen}))')
        raw = self.merge([f])
        self.a('{'); self.p('if True:'); self.A += raw[0][0]; self.P += raw[0][1]; self.p('    pass'); self.a('}')
    def s_arrloop(self):
        c = self.places(lambda x: T[x][1] == 'arr', 'ins')
        if not c: return self.s_show()
        v, path, ty, act, py = self.r.choice(c); e, n = T[ty][2]; i = self.new('lp'); base = self.pyref(v, py)
        self.a(f'for erg {i} in {act} {{'); self.p(f'for {i} in range({n}):')
        self.a(f'    println(int: show_{e}(v: abs {act}[{i}]));'); self.p(f'    W.say(W.show({e!r}, {base}[{i}]))')
        if not BOX[e] and self.r.random() < .6:
            ca, cp = self.cond()
            self.a(f'    if {ca} {{ {act}[{i}] = new_{e}(c: ins c); }}'); self.p(f'    if {cp}: {base}[{i}] = W.new({e!r})')
        elif self.r.random() < .5:
            self.a(f'    poke_{e}(v: ins {act}[{i}], c: ins c);'); self.p(f'    W.poke({e!r}, {base}, {i})')
        self.a('}')
    def s_tryfail(self):
        self.a(f'erg {self.new("q")} = tick(c: ins c, bad: bad)?;'); self.p('W.tick(bad)')
    def s_if(self):
        ca, cp = self.cond(); two = self.r.random() < .6
        yes = lambda: self.body(1, 4)
        raw = self.merge([yes, yes]) if two else self.merge([lambda: None, yes])[::-1]
        self.a(f'if {ca} {{'); self.p(f'if {cp}:'); self.A += raw[0][0]; self.P += raw[0][1]; self.p('    pass')
        if two:
            self.a('} else {'); self.p('else:'); self.A += raw[1][0]; self.P += raw[1][1]; self.p('    pass')
        self.a('}')
    def s_block(self):
        raw = self.merge([lambda: self.body(1, 4)])
        self.a('{'); self.p('if True:'); self.A += raw[0][0]; self.P += raw[0][1]; self.p('    pass'); self.a('}')
    def in_loop(self, ent, canbreak, f):
        old = (self.inloop, self.ent, self.canbreak); self.inloop, self.ent, self.canbreak = 1, ent, canbreak
        f()
        self.inloop, self.ent, self.canbreak = old
        if not self.div: self.fix(ent)
    def s_for(self):
        i = self.new('lp'); n = self.r.randint(1, 3); self.norm([v.name for v in self.vars]); ent = {v.name: set(self.moved[v.name]) for v in self.vars}
        def f(): self.sc.append(i); self.in_loop(ent, True, lambda: self.body(1, 5))
        A, P, *_ = self.sub(f)
        self.a(f'for erg {i}: Int in 0..{n} {{'); self.p(f'for {i}v in range({n}):'); self.p(f"    F['{i}'] = {i}v"); self.A += A; self.P += P; self.a('}')
    def s_loop(self):
        q = self.new('j'); n = self.r.randint(1, 3); self.norm([v.name for v in self.vars]); ent = {v.name: set(self.moved[v.name]) for v in self.vars}
        self.a(f'erg {q} = 0;'); self.p(f"F['{q}'] = 0"); self.sc.append(q); out = {}
        def ex():
            if self.r.random() < .5: self.body(1, 2)
            if self.div: raise Skip()
            self.norm(list(ent)); out['mv'] = {k: set(self.moved[k]) for k in ent}
        def f():
            # the exit of this loop runs inside it, so a jump there would be one of this loop
            jumps, self.inloop = self.inloop, 0
            try: A, P, *_ = self.sub(ex)
            finally: self.inloop = jumps
            self.a(f'if {q} == {n} {{'); self.p(f"if F['{q}'] == {n}:"); self.A += A; self.P += P; self.a('    break;'); self.p('    break'); self.a('}')
            self.a(f'{q} += 1;'); self.p(f"F['{q}'] += 1")
            self.in_loop(ent, False, lambda: self.body(1, 5))
        A, P, *_ = self.sub(f)
        self.a('loop {'); self.p('while True:'); self.A += A; self.P += P; self.a('}'); self.moved.update(out['mv'])
    def s_jump(self):
        ca, cp = self.cond(); w = self.r.choice(['continue', 'break'] if self.canbreak else ['continue'])
        def f():
            if self.r.random() < .4: self.body(1, 2)
            if not self.div: self.fix(self.ent)
            if not self.div: self.a(f'{w};'); self.p(w); self.div = True
        self.guarded(ca, cp, f)
    def s_early(self):
        ca, cp = self.cond()
        def f():
            if self.r.random() < .4: self.body(1, 2)
            if not self.div: self.ret()
        self.guarded(ca, cp, f)
    def guarded(self, ca, cp, f):
        A, P, *_ = self.sub(f); self.a(f'if {ca} {{'); self.p(f'if {cp}:'); self.A += A; self.P += P; self.p('    pass'); self.a('}')
    def ret(self):
        r = self.r
        if r.random() < .2: self.a(f'return Err({ERRN}.AllocationFailure);'); self.p('raise Try()')
        elif self.rty == 'Int': self.a('return Ok(c % 100);'); self.p('return W.c % 100')
        else:
            gs = [g for g in self.verbs if g['ret'] == self.rty]
            if gs and r.random() < .2: a, p = self.call(r.choice(gs), 0); self.a(f'return {a[:-1]};')
            elif r.random() < .25: a, p = self.cond_value(self.rty); self.a(f'return Ok({a});')
            else: a, p = self.expr(self.rty, 1); self.a(f'return Ok({a});')
            self.p(f'return {p}')
        self.div = True
    def s_case(self):
        r = self.r; mode = r.choice(['dat', 'dat', 'abs'])
        c = [x for x in self.places(lambda x: T[x][1] in ('opt', 'res', 'enum') and x != 'Flag', mode) if mode == 'abs' or x[1] == ()]
        if not c: return self.s_decl()
        v, path, ty, act, py = r.choice(c); _, k, d = T[ty]
        b = {'opt': 'Option', 'res': 'Result'}.get(k) or T[ty][0].split('[')[0]
        vs = [('Some', d), ('None', None)] if k == 'opt' else [('Ok', d[0]), ('Err', d[1])] if k == 'res' else d
        s = self.bind(self.pyref(v, py)); arms = [(vn, vt, self.new('p')) for vn, vt in vs]
        if mode == 'dat': self.moved[v.name].add(())
        def mk(vn, vt, nm):
            def f():
                if vt: x = self.declare(nm, vt, 'erg' if mode == 'dat' else 'abs'); self.p(f'{x.py} = {s}[1]')
                if r.random() < .8: self.body(1, 3)
            return f
        old = v.role
        if mode == 'abs': v.role = 'abs'          # the subject is frozen while it is observed
        try: raw = self.merge([mk(*arm) for arm in arms])
        finally: v.role = old
        self.a(f'case {mode} {act} {{')
        for i, ((vn, vt, nm), (A, P)) in enumerate(zip(arms, raw)):
            self.a(f'    {b}.{vn}' + (f'({nm})' if vt else '') + ' => {'); self.A += A; self.a('    },')
            self.p(f"{'if' if i == 0 else 'elif'} {s}[0] == '{vn}':"); self.P += P; self.p('    pass')
        self.a('};')

    def verb(self, name, params, rty):
        self.A, self.P, self.ia, self.ip, self.vars, self.moved, self.sc = [], [], 1, 2, [], {}, []
        self.inloop, self.ent, self.canbreak, self.depth, self.div, self.rty = 0, None, False, 0, False, rty
        self.budget = self.r.randint(5, 14); sig, psig = [], []
        for pn, pt, role in params:
            if role == 'ins': self.vars.append(Var(pn, pt, f'{pn}c[{pn}k]', 'ins')); self.moved[pn] = set(); psig += [f'{pn}c', f'{pn}k']
            else: v = self.declare(pn, pt, 'erg' if role == 'dat' else 'abs'); psig.append(pn); self.p(f'{v.py} = {pn}')
            sig.append(f'{role} {pn}: {T[pt][0]}')
            if role == 'dat' and self.r.random() < .8:
                self.moved[pn].add(()); n = 'd' + pn; self.a(f'erg {n} = {pn};'); v = self.declare(n, pt); self.p(f'{v.py} = {pn}')
                if T[pt][1] in ('opt', 'res'): self.a(f'println(int: show_{pt}(v: abs {n}));'); self.p(f'W.say(W.show({pt!r}, {v.py}))')
        while self.budget > 0 and not self.div: self.stmt()
        for _ in range(6):
            if self.div: break
            st = (len(self.A), len(self.P), {k: set(x) for k, x in self.moved.items()})
            try: self.ret()
            except Skip: del self.A[st[0]:], self.P[st[1]:]; self.moved = st[2]; self.div = False
        if not self.div: raise Skip()
        rt = 'Int' if rty == 'Int' else T[rty][0]
        act = f'{EFF}verb {name}({", ".join(sig + ["ins c: Int", "erg bad: Int"])}) -> Result[{rt}, {ERRN}] {{\n' + '\n'.join(self.A) + '\n}\n'
        return act, f'    def {name}({", ".join(psig + ["bad"])}):\n        F = {{}}\n' + '\n'.join(self.P) + '\n'

    def program(self):
        r = self.r; acts, pys = [], []
        for i in range(r.randint(0, 2)):
            ps = [(f'a{i}{j}', r.choice(self.pre), r.choice(['dat', 'dat', 'ins', 'abs'])) for j in range(r.randint(0, 2))]
            rty = r.choice(self.pre); a, p = self.verb(f'g{i}', ps, rty); acts.append(a); pys.append(p)
            self.verbs.append({'name': f'g{i}', 'params': ps, 'ret': rty})
        a, p = self.verb('run', [], 'Int'); acts.append(a); pys.append(p)
        b1, b2 = r.randint(1, 6), r.randint(3, 25)
        main = f'''{EFF}verb once(ins c: Int, erg bad: Int) {{
    erg r = run(c: ins c, bad: bad);
    println(int: case dat r {{ Result.Ok(v) => v, Result.Err(_) => 77777, }});
}}
{EFF}verb main() -> Int {{
    erg c = 0;
    once(c: ins c, bad: 0);
    once(c: ins c, bad: c + {b1});
    once(c: ins c, bad: c + {b2});
    return 0;
}}
'''
        py = 'def prog(W, Try):\n' + '\n'.join(pys) + f'''
    def once(bad):
        try: W.say(run(bad))
        except Try: W.say(77777)
    once(0); once(W.c + {b1}); once(W.c + {b2})
'''
        return prelude(self.types) + '\n' + '\n'.join(acts) + main, py

def generate(seed):
    for k in range(20):
        try: return Gen(f'{seed}/{k}').program()
        except Skip: continue
    return None

def expected(py):
    W = Model(); env = {}; exec(compile(py, 'model', 'exec'), env); env['prog'](W, Try); return W.out

# ------------------------------------------------------------------ running
def sh(cmd, cwd, to):
    try:
        x = subprocess.run(cmd, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=to)
        return x.returncode, x.stdout.decode(errors='replace'), x.stderr.decode(errors='replace')
    except subprocess.TimeoutExpired: return 'timeout', '', ''
def workdir(slot):
    d = f'{WORK}/w{slot}'; os.makedirs(d + '/src', exist_ok=True)
    open(d + '/Actus.toml', 'w').write(MANIFEST)
    if not os.path.exists(d + '/Actus.lock'): sh([ACTUS, 'lock'], d, 60)
    return d
VG = ['valgrind', '-q', '--error-exitcode=99', '--leak-check=full', '--errors-for-leak-kinds=definite']
def judge(d, src, want, vg=True):
    open(d + '/src/main.act', 'w').write(src)
    rc, o, e = sh([ACTUS, 'check'], d, 20)
    if rc != 0:
        codes = sorted(set(re.findall(r'error\[(E\d+)\]', e)))
        return ('reject:' + '+'.join(codes), e) if rc == 1 and codes else ('CHECK-CRASH', f'{rc}\n{e}')
    bins = {b: f'{d}/p.{b}' for b in ('llvm', 'cranelift')}
    try:
        for b, f in bins.items():
            rc, o, e = sh([ACTUS, 'build', '--backend', b, '--emit', 'exe', '-o', f], d, 60)
            if rc != 0: return 'BUILD', f'{b} {rc} {e}'
        outs = {b: sh([f], d, 10) for b, f in bins.items()}
        log = ''.join(f'{b}: rc={x[0]} {x[1].split()} {x[2][:300]}\n' for b, x in outs.items()) + f'want: {want}\n'
        if outs['llvm'][:2] != outs['cranelift'][:2]: return 'DIFF', log
        rc, o, e = outs['llvm']
        if rc != 0: return 'EXIT', log
        if vg:
            for b, f in bins.items():
                rc, _, e = sh(VG + [f], d, 60)
                if rc != 0: return 'VALGRIND', f"{b} rc={rc} {re.findall(r'==[0-9]+== ([A-Z0-9][^=]*)', e)[:1]}\n{e[:3000]}\n{log}"
        lines = [int(x) for x in o.split()]; got = [x for x in lines if x >= 0]
        cm = collections.Counter(x - 100000 for x in lines if x > 100000); cg = collections.Counter(-x for x in lines if x < 0)
        if cm != cg: return 'BALANCE', f'not dropped {dict(cm - cg)} dropped again {dict(cg - cm)}\n{log}'
        if want is not None and got != want:
            i = next((i for i, (x, y) in enumerate(zip(got, want)) if x != y), 'len')
            return 'VALUE', f'at {i}\n got {got}\n{log}'
        return 'ok', ''
    finally:
        for f in bins.values():
            if os.path.exists(f): os.remove(f)
def run_seed(seed, slot, vg=True):
    g = generate(seed)
    if g is None: return seed, 'nogen', '', ''
    src, py = g
    try: want = expected(py)
    except Exception as x: return seed, 'MODEL', f'{type(x).__name__} {x}\n{py}', src
    k, log = judge(workdir(slot), src, want, vg)
    return seed, k, log, src

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--seeds', default='0..100'); ap.add_argument('--jobs', type=int, default=2)
    ap.add_argument('--no-valgrind', action='store_true'); ap.add_argument('--out', default=WORK + '/out')
    ap.add_argument('--show'); ap.add_argument('--one'); ap.add_argument('--file'); ap.add_argument('--stop-after', type=int, default=10**9)
    a = ap.parse_args()
    if a.show:
        g = generate(a.show)
        if g is None: print(f'seed {a.show} makes no program'); return
        src, py = g; print(src); print(py, expected(py), file=sys.stderr); return
    if a.one: x = run_seed(a.one, 9); print(x[1]); print(x[2]); return
    if a.file: k, log = judge(workdir(8), open(a.file).read(), None); print(k); print(log); return
    lo, hi = map(int, a.seeds.split('..')); cnt = collections.Counter(); t0 = time.time(); jobs = min(a.jobs, 2); slots = list(range(jobs))
    def task(s):
        if time.time() - t0 > a.stop_after: return s, 'skipped', '', ''
        sl = slots.pop()
        try: return run_seed(str(s), sl, not a.no_valgrind)
        finally: slots.append(sl)
    with cf.ThreadPoolExecutor(jobs) as ex:
        for s, k, log, src in ex.map(task, range(lo, hi)):
            cnt[k] += 1
            os.makedirs(a.out, exist_ok=True)
            if k.startswith('reject'): open(f'{a.out}/rejects.txt', 'a').write(f'{s} {log.splitlines()[0]}\n')
            elif k not in ('ok', 'nogen', 'skipped'):
                d = f'{a.out}/{k}'; os.makedirs(d, exist_ok=True)
                open(f'{d}/{s}.act', 'w').write(src); open(f'{d}/{s}.log', 'w').write(log)
                print(s, k, log.splitlines()[0][:240] if log else '', flush=True)
            n = sum(cnt.values())
            if n % 100 == 0: print(f'[{n} {time.time()-t0:.0f}s]', dict(cnt), flush=True)
    print('DONE', dict(cnt))
    if any(k not in ('ok', 'nogen', 'skipped') and not k.startswith('reject') for k in cnt): sys.exit(1)
if __name__ == '__main__': main()
