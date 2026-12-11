//! Programs of a package, two modules and a program that import one another,
//! printed twice: with the names that all of them share and with unique ones.

use std::fmt::Write;

/// The modules, in the order in which one can import another.
pub const MODULES: [&str; 4] = ["dep", "left", "right", "main"];
const MAIN: usize = 3;

/// Whether the declarations of two modules share their names.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Names {
    Shared,
    Unique,
}

/// The declarations that a module can have. What depends on a declaration is exported with it.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Part {
    /// `struct Cell` with `make` and `weigh`.
    Cell,
    /// `role Tell` with the generic `show` and the dynamic `seen`.
    Tell,
    /// `struct Held[T]` with the generic `hold` and `kept`.
    Held,
    /// `enum Kind` with `kind` and `read`.
    Kind,
    /// `const BASE`.
    Base,
    /// `verb go`.
    Go,
    /// The generic `pass`, which hands its participant on to the `show` of another module.
    Pass,
}

const PARTS: [Part; 7] =
    [Part::Cell, Part::Tell, Part::Held, Part::Kind, Part::Base, Part::Go, Part::Pass];

fn names_of(part: Part) -> &'static [&'static str] {
    match part {
        Part::Cell => &["Cell", "make", "weigh"],
        Part::Tell => &["Tell", "show", "seen"],
        Part::Held => &["Held", "hold", "kept"],
        Part::Kind => &["Kind", "kind", "read"],
        Part::Base => &["BASE"],
        Part::Go => &["go"],
        Part::Pass => &["pass"],
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

struct Import {
    module: usize,
    binding: String,
    open: bool,
    selected: Vec<&'static str>,
}

struct Module {
    /// Each declaration that the module has, and whether it is exported.
    parts: Vec<(Part, bool)>,
    imports: Vec<Import>,
    /// The module whose `show` the `pass` of this one calls.
    passes_to: usize,
    /// Where its declarations are: the facade, a sibling file or a child module.
    place: usize,
    /// How the fields of its `Cell` lie, and whether it has a drop contract.
    shape: usize,
    contract: bool,
}

/// The module `place` performs the role of `role` for the `Cell` of `cell`.
struct Performance {
    place: usize,
    role: usize,
    cell: usize,
}

pub struct World {
    modules: Vec<Module>,
    performances: Vec<Performance>,
    random: Random,
}

impl World {
    pub fn new(seed: u64) -> Self {
        let mut world =
            Self { modules: Vec::new(), performances: Vec::new(), random: Random(seed) };
        for index in 0..MODULES.len() {
            let module = world.module(index);
            world.modules.push(module);
            world.choose_pass(index);
        }
        for role in 0..MODULES.len() {
            for cell in 0..MODULES.len() {
                world.choose_performance(role, cell);
            }
        }
        world
    }

    fn module(&mut self, index: usize) -> Module {
        let mut parts = Vec::new();
        for part in PARTS {
            if part != Part::Pass && (index == MAIN || self.random.chance(75)) {
                let exported = index != MAIN && self.random.chance(65);
                parts.push((part, exported));
            }
        }
        let mut imports: Vec<Import> = Vec::new();
        for module in 0..index {
            if index == MAIN || self.random.chance(65) {
                let import = self.import(index, module, &parts, &imports);
                imports.push(import);
            }
        }
        Module {
            parts,
            imports,
            passes_to: index,
            place: if index == MAIN { 0 } else { self.random.below(3) },
            shape: self.random.below(3),
            contract: self.random.chance(35),
        }
    }

    /// An import of `module` under its own name, or under an alias, which can be the name of
    /// another module. It opens or selects names that mean one declaration in the importer.
    fn import(
        &mut self,
        importer: usize,
        module: usize,
        own: &[(Part, bool)],
        others: &[Import],
    ) -> Import {
        let free = |name: &str| {
            name != MODULES[importer] && others.iter().all(|other| other.binding != name)
        };
        let mut bindings = vec![MODULES[module].to_owned(), format!("to_{}", MODULES[module])];
        let aliases = MODULES[..importer].iter().filter(|name| importer != MAIN && free(name));
        bindings.extend(aliases.map(|name| (*name).to_owned()));
        bindings.retain(|name| free(name));
        let binding = bindings.swap_remove(self.random.below(bindings.len()));
        let taken = |part: Part| {
            own.iter().any(|(held, _)| *held == part)
                || others.iter().any(|other| {
                    other.open && self.exports(other.module, part)
                        || other.selected.iter().any(|name| names_of(part).contains(name))
                })
        };
        let exported = PARTS.into_iter().filter(|part| self.exports(module, *part));
        let (clash, clear): (Vec<_>, Vec<_>) = exported.partition(|part| taken(*part));
        let open = clash.is_empty() && self.random.chance(60);
        let mut selected = Vec::new();
        if !open && !clear.is_empty() && self.random.chance(50) {
            selected.extend_from_slice(names_of(clear[self.random.below(clear.len())]));
            selected.push("run");
        }
        Import { module, binding, open, selected }
    }

    fn choose_pass(&mut self, index: usize) {
        let targets =
            (0..index).filter(|target| self.sees(index, *target, Part::Tell)).collect::<Vec<_>>();
        let brought = self.modules[index].imports.iter().any(|import| {
            import.open && self.exports(import.module, Part::Pass)
                || import.selected.contains(&"pass")
        });
        if brought || targets.is_empty() || !self.random.chance(70) {
            return;
        }
        let exported = index != MAIN && self.random.chance(70);
        let target = targets[self.random.below(targets.len())];
        self.modules[index].passes_to = target;
        self.modules[index].parts.push((Part::Pass, exported));
    }

    fn choose_performance(&mut self, role: usize, cell: usize) {
        let places = (0..MODULES.len())
            .filter(|place| {
                self.sees(*place, role, Part::Tell) && self.sees(*place, cell, Part::Cell)
            })
            .collect::<Vec<_>>();
        if !places.is_empty() && self.random.chance(65) {
            let place = places[self.random.below(places.len())];
            self.performances.push(Performance { place, role, cell });
        }
    }

    fn has(&self, module: usize, part: Part) -> bool {
        self.modules[module].parts.iter().any(|(held, _)| *held == part)
    }

    fn exports(&self, module: usize, part: Part) -> bool {
        self.modules[module].parts.iter().any(|(held, exported)| *held == part && *exported)
    }

    /// Whether `module` can name the declaration `part` of `owner`.
    fn sees(&self, module: usize, owner: usize, part: Part) -> bool {
        if module == owner {
            return self.has(owner, part);
        }
        let import = self.modules[module].imports.iter().find(|import| import.module == owner);
        self.exports(owner, part)
            && import.is_some_and(|import| {
                import.selected.is_empty() || import.selected.contains(&names_of(part)[0])
            })
    }

    /// The declarations `part` that `module` can name, by their owners.
    fn seen(&self, module: usize, part: Part) -> Vec<usize> {
        (0..MODULES.len()).filter(|owner| self.sees(module, *owner, part)).collect()
    }

    fn performs(&self, role: usize, cell: usize) -> bool {
        self.performances.iter().any(|made| made.role == role && made.cell == cell)
    }

    /// The files of the project.
    pub fn files(&self, seed: u64, names: Names) -> Vec<(String, String)> {
        let mut files = Vec::new();
        for (index, module) in self.modules.iter().enumerate() {
            let printer = Printer { world: self, index, names };
            let text =
                printer.module(&mut Random(seed.wrapping_mul(31).wrapping_add(index as u64)));
            let name = MODULES[index];
            let root = match name {
                "main" => {
                    files.push(("src/main.act".to_owned(), text));
                    continue;
                }
                "dep" => "deps/dep/src/dep".to_owned(),
                _ => format!("src/{name}"),
            };
            match module.place {
                0 => files.push((format!("{root}/{name}.act"), text)),
                1 => {
                    files.push((format!("{root}/{name}.act"), "open body;\n".to_owned()));
                    files.push((format!("{root}/body.act"), text));
                }
                _ => {
                    files.push((format!("{root}/{name}.act"), "open inner;\n".to_owned()));
                    files.push((format!("{root}/inner/inner.act"), text));
                }
            }
        }
        files
    }
}

/// Prints one module of a world.
struct Printer<'a> {
    world: &'a World,
    index: usize,
    names: Names,
}

impl Printer<'_> {
    /// The name that `owner` gives its declaration `name`.
    fn declared(&self, owner: usize, name: &str) -> String {
        match self.names {
            Names::Shared => name.to_owned(),
            Names::Unique if name == "BASE" => {
                format!("{name}_{}", MODULES[owner].to_uppercase())
            }
            Names::Unique if name.starts_with(char::is_uppercase) => {
                let (first, rest) = MODULES[owner].split_at(1);
                format!("{name}{}{rest}", first.to_uppercase())
            }
            Names::Unique => format!("{name}_{}", MODULES[owner]),
        }
    }

    /// The spelling of the declaration `name` of `owner` in this module.
    fn spell(&self, owner: usize, name: &str) -> String {
        let declared = self.declared(owner, name);
        if owner == self.index {
            return declared;
        }
        let imports = &self.world.modules[self.index].imports;
        let import = imports.iter().find(|import| import.module == owner).expect("an import");
        if import.open || import.selected.contains(&name) {
            declared
        } else {
            format!("{}::{declared}", import.binding)
        }
    }

    fn module(&self, random: &mut Random) -> String {
        let module = &self.world.modules[self.index];
        let mut text = self.imports();
        for (part, exported) in &module.parts {
            let open = if *exported { "open " } else { "" };
            self.part(&mut text, *part, open);
        }
        for (number, made) in self.world.performances.iter().enumerate() {
            if made.place == self.index {
                self.performance(&mut text, number, made);
            }
        }
        self.run(&mut text, random);
        text
    }

    fn imports(&self) -> String {
        let mut text = "\"\"\"A module.\"\"\"\nimport {".to_owned();
        for import in &self.world.modules[self.index].imports {
            let open = if import.open { "open " } else { "" };
            let module = MODULES[import.module];
            write!(text, " {open}{module}").expect("write");
            if import.binding != module {
                write!(text, " as {}", import.binding).expect("write");
            }
            if !import.selected.is_empty() {
                let performed = self.world.performances.iter().any(|p| p.role == import.module);
                let names = import.selected.iter().filter(|name| **name != "seen" || performed);
                let names = names.map(|name| self.declared(import.module, name));
                write!(text, " {{ {} }}", names.collect::<Vec<_>>().join(", ")).expect("write");
            }
            text.push(',');
        }
        if self.world.modules[self.index].imports.is_empty() {
            return "\"\"\"A module.\"\"\"\n".to_owned();
        }
        text + " };\n"
    }

    fn part(&self, text: &mut String, part: Part, open: &str) {
        let tag = (self.index + 1) * 1000;
        let name = |name: &str| self.declared(self.index, name);
        match part {
            Part::Cell => return self.cell(text, open),
            Part::Tell => {
                let (tell, show, method) = (name("Tell"), name("show"), name("tell"));
                writeln!(text, "{open}role {tell} {{ verb {method}(abs self: Self) -> Int; }}\n{open}verb {show}[T: {tell}](abs t: T) -> Int {{ return {method}(self: abs t) * 10 + {tag}; }}")
                    .expect("write");
                // A dynamic participant has a type that performs the role.
                if !self.world.performances.iter().any(|made| made.role == self.index) {
                    return;
                }
                writeln!(text, "{open}verb {}(abs t: dynamic {tell}) -> Int {{ return {method}(self: abs t) * 10 + {tag} + 1; }}", name("seen"))
            }
            Part::Held => {
                let (held, hold, kept) = (name("Held"), name("hold"), name("kept"));
                writeln!(text, "{open}struct {held}[T] {{ n: Int, erg v: T, }}\n{open}verb {hold}[T](dat v: T) -> {held}[T] {{ return {held}[T] {{ n: {tag}, v: v, }}; }}\n{open}verb {kept}[T](abs h: {held}[T]) -> Int {{ return h.n; }}")
            }
            Part::Kind => {
                let (kind, make, read) = (name("Kind"), name("kind"), name("read"));
                writeln!(text, "{open}enum {kind} {{ One(Int), Two, }}\n{open}verb {make}(erg n: Int) -> {kind} {{ if n == 0 {{ return {kind}.Two; }} return {kind}.One(n); }}\n{open}verb {read}(abs k: {kind}) -> Int {{ return case abs k {{ {kind}.One(n) => n + {tag}, {kind}.Two => {tag}, }}; }}")
            }
            Part::Base => writeln!(text, "{open}const {}: Int = {tag} + 7;", name("BASE")),
            Part::Go => {
                writeln!(text, "{open}verb {}(erg n: Int) -> Int {{ return n + {tag}; }}", name("go"))
            }
            Part::Pass => {
                let target = self.world.modules[self.index].passes_to;
                let (tell, show) = (self.spell(target, "Tell"), self.spell(target, "show"));
                writeln!(text, "{open}verb {}[T: {tell}](abs t: T) -> Int {{ return {show}(t: abs t) + 5; }}", name("pass"))
            }
        }
        .expect("write");
    }

    fn cell(&self, text: &mut String, open: &str) {
        let module = &self.world.modules[self.index];
        let name = |name: &str| self.declared(self.index, name);
        let (cell, make, weigh) = (name("Cell"), name("make"), name("weigh"));
        let (fields, values) = match module.shape {
            0 => ("n: Int,", "n: n,"),
            1 => ("pad: u64, more: u64, n: Int,", "pad: 9u64, more: 9u64, n: n,"),
            _ => ("n: Int, erg b: Buffer,", "n: n, b: Buffer[4],"),
        };
        let tag = (self.index + 1) * 1000;
        writeln!(text, "{open}struct {cell} {{ {fields} }}\n{open}verb {make}(erg n: Int) -> {cell} {{ return {cell} {{ {values} }}; }}\n{open}verb {weigh}(abs c: {cell}) -> Int {{ return c.n + {tag}; }}")
            .expect("write");
        if module.contract {
            writeln!(text, "perform Drop for {cell} {{ verb drop(ins self: {cell}) {{ println(int: 0 - {tag}); }} }}")
                .expect("write");
        }
    }

    fn performance(&self, text: &mut String, number: usize, made: &Performance) {
        let (role, cell) = (self.spell(made.role, "Tell"), self.spell(made.cell, "Cell"));
        let method = self.declared(made.role, "tell");
        writeln!(text, "perform {role} for {cell} {{ verb {method}(abs self: {cell}) -> Int {{ return self.n + {}; }} }}", (number + 1) * 100)
            .expect("write");
    }

    /// The verb that uses what the module can name.
    fn run(&self, text: &mut String, random: &mut Random) {
        let (open, name) = match self.index {
            MAIN => ("", "main".to_owned()),
            index => ("open ", self.declared(index, "run")),
        };
        writeln!(text, "{open}verb {name}() -> Int {{").expect("write");
        for import in &self.world.modules[self.index].imports {
            if self.index == MAIN {
                let run = format!("{}::{}", import.binding, self.declared(import.module, "run"));
                writeln!(text, "    println(int: {run}());").expect("write");
            }
        }
        for number in 0..7 {
            self.statement(text, number, random);
        }
        writeln!(text, "    return 0;\n}}").expect("write");
    }

    fn statement(&self, text: &mut String, number: usize, random: &mut Random) {
        let pick = |part: Part, random: &mut Random| {
            let seen = self.world.seen(self.index, part);
            (!seen.is_empty()).then(|| seen[random.below(seen.len())])
        };
        match random.below(6) {
            0 => {
                let Some(owner) = pick(Part::Kind, random) else { return };
                let (kind, read) = (self.spell(owner, "kind"), self.spell(owner, "read"));
                writeln!(text, "    erg k{number} = {kind}(n: {number}); println(int: {read}(k: abs k{number}));")
            }
            1 => {
                let Some(owner) = pick(Part::Base, random) else { return };
                writeln!(text, "    println(int: {});", self.spell(owner, "BASE"))
            }
            2 => {
                let Some(owner) = pick(Part::Go, random) else { return };
                writeln!(text, "    println(int: {}(n: {number}));", self.spell(owner, "go"))
            }
            _ => {
                let Some(owner) = pick(Part::Cell, random) else { return };
                self.cell_statement(text, number, owner, random);
                return;
            }
        }
        .expect("write");
    }

    /// Statements about a `Cell` of `owner`: what each role that it performs says of it, and
    /// then a value that takes it over.
    fn cell_statement(&self, text: &mut String, number: usize, owner: usize, random: &mut Random) {
        let (make, weigh) = (self.spell(owner, "make"), self.spell(owner, "weigh"));
        writeln!(
            text,
            "    erg c{number} = {make}(n: {number}); println(int: {weigh}(c: abs c{number}));"
        )
        .expect("write");
        let performed = (0..MODULES.len()).filter(|role| self.world.performs(*role, owner));
        let performed = performed.collect::<Vec<_>>();
        for role in &performed {
            if self.world.sees(self.index, *role, Part::Tell) {
                let (show, seen) = (self.spell(*role, "show"), self.spell(*role, "seen"));
                let written = format!("[{}]", self.spell(owner, "Cell"));
                let written = if random.chance(40) { written.as_str() } else { "" };
                writeln!(text, "    println(int: {show}{written}(t: abs c{number})); println(int: {seen}(t: abs c{number}));")
                    .expect("write");
                if performed.len() == 1 {
                    let method = self.declared(*role, "tell");
                    writeln!(text, "    println(int: {method}(self: abs c{number}));")
                        .expect("write");
                }
            }
            for passer in self.world.seen(self.index, Part::Pass) {
                if self.world.modules[passer].passes_to == *role {
                    let pass = self.spell(passer, "pass");
                    writeln!(text, "    println(int: {pass}(t: abs c{number}));").expect("write");
                }
            }
        }
        let holders = self.world.seen(self.index, Part::Held);
        if !holders.is_empty() && random.chance(60) {
            let holder = holders[random.below(holders.len())];
            let (hold, kept) = (self.spell(holder, "hold"), self.spell(holder, "kept"));
            writeln!(text, "    erg h{number} = {hold}(v: dat c{number}); println(int: {kept}(h: abs h{number}) + h{number}.v.n);")
                .expect("write");
        }
    }
}
