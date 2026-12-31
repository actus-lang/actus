//! Structs, enums and packs of one name in two modules are two types (REQ-MOD-0011,
//! REQ-TYPE-0027, ADR-0141): a value of one is not a value of the other whatever their shape, an
//! unqualified use that two offers can answer is `E1155` (REQ-MOD-0012), and the program built
//! from them runs the same on every back end.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project with `main.act` and the modules `wire_home` and `wire_work`, each a facade that opens
/// `body` and a `body.act` with the given text.
fn project(main: &str, home: &str, work: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-type-coexistence-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let mut files = vec![("Actus.toml".to_owned(), MANIFEST.to_owned())];
    files.push(("src/main.act".to_owned(), main.to_owned()));
    for (module, body) in [("wire_home", home), ("wire_work", work)] {
        files.push((
            format!("src/{module}/{module}.act"),
            "\"\"\"Facade.\"\"\"\nopen body;\n".to_owned(),
        ));
        files.push((format!("src/{module}/body.act"), body.to_owned()));
    }
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn backends() -> Vec<&'static str> {
    let mut backends = Vec::new();
    if cfg!(feature = "llvm") {
        backends.push("llvm");
    }
    if cfg!(feature = "cranelift") {
        backends.push("cranelift");
    }
    backends
}

/// Checks the project and runs it on every back end; returns the exit status.
fn run_everywhere(root: &Path) -> i32 {
    let check = actus(root, &["check", "--strict"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let statuses = backends()
        .into_iter()
        .map(|backend| {
            actus(root, &["run", "--backend", backend]).status.code().expect("the program exits")
        })
        .collect::<Vec<_>>();
    assert!(statuses.windows(2).all(|pair| pair[0] == pair[1]), "backends disagree: {statuses:?}");
    statuses[0]
}

/// The error text of `check --strict`, which must fail.
fn rejected(root: &Path) -> String {
    let check = actus(root, &["check", "--strict"]);
    assert!(!check.status.success(), "the project was accepted");
    String::from_utf8_lossy(&check.stderr).into_owned()
}

const HOME: &str = "\"\"\"Header of the home owner: a length.\"\"\"\nopen struct Header {\n    \"\"\"Length of the frame in bytes.\"\"\"\n    length: Int,\n}\n\n\"\"\"Builds a home header.\"\"\"\nopen verb home_header(abs length: Int) -> Header {\n    return Header { length: length };\n}\n";
const WORK: &str = "\"\"\"Header of the work owner: a length and flags.\"\"\"\nopen struct Header {\n    \"\"\"Length of the frame in bytes.\"\"\"\n    length: Int,\n    \"\"\"Flag bits of the frame.\"\"\"\n    flags: Int,\n}\n\n\"\"\"Builds a work header.\"\"\"\nopen verb work_header(abs length: Int) -> Header {\n    return Header { length: length, flags: 3 };\n}\n\n\"\"\"Reads the length of a work header.\"\"\"\nopen verb work_length(abs header: Header) -> Int {\n    return header.length;\n}\n";
/// The work module with a `Header` of the same shape and text as the home one.
const WORK_SAME: &str = "\"\"\"Header of the home owner: a length.\"\"\"\nopen struct Header {\n    \"\"\"Length of the frame in bytes.\"\"\"\n    length: Int,\n}\n\n\"\"\"Builds a work header.\"\"\"\nopen verb work_header(abs length: Int) -> Header {\n    return Header { length: length };\n}\n\n\"\"\"Reads the length of a work header.\"\"\"\nopen verb work_length(abs header: Header) -> Int {\n    return header.length;\n}\n";

/// REQ-MOD-0011, REQ-TYPE-0027
#[test]
fn structs_of_one_name_in_two_modules_are_two_types_each_used_by_its_own_fields() {
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"Builds one header of each owner and returns the work flags.\"\"\"\nverb main() -> Int {\n    erg home: wire_home::Header = wire_home::home_header(length: abs 1);\n    erg work: wire_work::Header = wire_work::work_header(length: abs 2);\n    return home.length + work.length + work.flags;\n}\n";
    let root = project(main, HOME, WORK);
    assert_eq!(run_everywhere(&root), 6);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011, REQ-TYPE-0027
#[test]
fn enums_of_one_name_in_two_modules_are_two_types() {
    let home = "\"\"\"Kind of the home owner.\"\"\"\nopen enum Kind {\n    \"\"\"Data.\"\"\"\n    Data,\n    \"\"\"Ack.\"\"\"\n    Ack,\n}\n";
    let work = "\"\"\"Kind of the work owner.\"\"\"\nopen enum Kind {\n    \"\"\"Data.\"\"\"\n    Data,\n    \"\"\"Ack.\"\"\"\n    Ack,\n    \"\"\"Nak.\"\"\"\n    Nak,\n}\n";
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"Binds a variant of each Kind.\"\"\"\nverb main() -> Int {\n    erg home: wire_home::Kind = wire_home::Kind.Ack;\n    erg work: wire_work::Kind = wire_work::Kind.Nak;\n    return case work {\n        wire_work::Kind.Nak => 7,\n        _ => 0,\n    };\n}\n";
    let root = project(main, home, work);
    assert_eq!(run_everywhere(&root), 7);
    let _ = fs::remove_dir_all(root);
}

/// A struct of one module and an enum of another have one name: only the enum has constructors, and
/// a module offers no constructor of a type that it does not declare.
/// REQ-TYPE-0093
/// GitHub issue #397
#[test]
fn a_constructor_belongs_to_the_module_that_declares_the_enum() {
    let home = "\"\"\"Kind of the home owner.\"\"\"\nopen struct Kind {\n    \"\"\"Length.\"\"\"\n    length: Int,\n}\n";
    let work = "\"\"\"Kind of the work owner.\"\"\"\nopen enum Kind {\n    \"\"\"Ack.\"\"\"\n    Ack,\n    \"\"\"Data.\"\"\"\n    Data(Int),\n}\n";
    let main = |constructor: &str| {
        format!(
            "import wire_home;\nimport wire_work;\n\n\"\"\"Binds a Kind.\"\"\"\nverb main() -> Int {{\n    erg kind = {constructor};\n    return case kind {{\n        wire_work::Kind.Data(length) => length,\n        _ => 0,\n    }};\n}}\n"
        )
    };
    let root = project(&main("wire_work::Kind.Data(7)"), home, work);
    assert_eq!(run_everywhere(&root), 7);
    let _ = fs::remove_dir_all(root);
    for (constructor, code) in [
        ("wire_home::Kind.Data(7)", "E1152"),
        ("wire_home::Kind.Ack", "E1031"),
        ("wire_home::Option[Int].Some(7)", "E1152"),
        ("wire_home::Option[Int].None", "E1031"),
        ("nowhere::Kind.Data(7)", "E1152"),
    ] {
        let root = project(&main(constructor), home, work);
        let stderr = rejected(&root);
        assert!(stderr.contains(&format!("error[{code}]")), "{constructor}: {stderr}");
        let _ = fs::remove_dir_all(root);
    }
}

/// REQ-MOD-0011, REQ-TYPE-0027
#[test]
fn identical_structs_of_two_modules_are_two_types_and_are_not_interchangeable() {
    let used = "import wire_home;\nimport wire_work;\n\n\"\"\"Builds each header and uses it with its own qualifier.\"\"\"\nverb main() -> Int {\n    erg home: wire_home::Header = wire_home::home_header(length: abs 1);\n    erg work: wire_work::Header = wire_work::work_header(length: abs 2);\n    return home.length + work.length;\n}\n";
    let root = project(used, HOME, WORK_SAME);
    assert_eq!(run_everywhere(&root), 3);
    let _ = fs::remove_dir_all(root);
    let mixed = "import wire_home;\nimport wire_work;\n\n\"\"\"Binds a work header to a home header.\"\"\"\nverb main() -> Int {\n    erg mixed: wire_home::Header = wire_work::work_header(length: abs 2);\n    return mixed.length;\n}\n";
    let root = project(mixed, HOME, WORK_SAME);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1027]")
            && stderr.contains("expected `wire_home::Header`, found `wire_work::Header`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-TYPE-0027
#[test]
fn a_value_of_one_type_is_not_an_argument_for_the_other() {
    let wrong = "import wire_home;\nimport wire_work;\n\n\"\"\"Passes a home header where a work header is expected.\"\"\"\nverb main() -> Int {\n    erg home: wire_home::Header = wire_home::home_header(length: abs 4);\n    return wire_work::work_length(header: abs home);\n}\n";
    let root = project(wrong, HOME, WORK_SAME);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1025]")
            && stderr.contains("expected `wire_work::Header`, found `wire_home::Header`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
    let right = wrong.replace(
        "erg home: wire_home::Header = wire_home::home_header",
        "erg home: wire_work::Header = wire_work::work_header",
    );
    let root = project(&right, HOME, WORK_SAME);
    assert_eq!(run_everywhere(&root), 4);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
#[test]
fn a_type_of_the_program_and_one_of_a_module_of_one_name_coexist() {
    let main = "import wire_home;\n\n\"\"\"Header of the program itself.\"\"\"\nstruct Header {\n    \"\"\"Length.\"\"\"\n    length: Int,\n}\n\n\"\"\"Uses the own header and the imported one by its qualifier.\"\"\"\nverb main() -> Int {\n    erg own: Header = Header { length: 1 };\n    erg other: wire_home::Header = wire_home::home_header(length: abs 2);\n    return own.length + other.length;\n}\n";
    let root = project(main, HOME, WORK);
    assert_eq!(run_everywhere(&root), 3);
    let _ = fs::remove_dir_all(root);
}

/// One struct that two imports reach, one through the module between them, is one declaration,
/// and the type of the program that writes the same fields is another.
///
/// REQ-TYPE-0099, REQ-MOD-0011
/// GitHub issue #404
#[test]
fn a_struct_that_two_imports_reach_is_declared_once() {
    let home = "\"\"\"A page.\"\"\"\nopen struct Page { \"\"\"The count.\"\"\" n: Int, }\n\
        \"\"\"Makes a page of the count n.\"\"\"\nopen verb page(erg n: Int) -> Page { \
        return Page { n: n, }; }\n";
    let work = "import wire_home;\n\"\"\"The count of a page that is observed.\"\"\"\n\
        open verb count(abs of: wire_home::Page) -> Int { return of.n; }\n";
    let main = "import wire_home;\nimport wire_work;\n\"\"\"The program's own.\"\"\"\n\
        struct Page { \"\"\"The count.\"\"\" n: Int, }\n\"\"\"Adds the counts of two pages.\"\"\"\n\
        verb main() -> Int { erg own = Page { n: 2, }; erg made = wire_home::page(n: 40); \
        return wire_work::count(of: abs made) + own.n; }\n";
    assert_eq!(run_everywhere(&project(main, home, work)), 42);
}

/// REQ-MOD-0012
#[test]
fn an_unqualified_type_that_two_opened_modules_offer_is_ambiguous_and_names_both() {
    let main = "import { open wire_home, open wire_work };\n\n\"\"\"Names Header while two opened modules export one.\"\"\"\nverb main() -> Int {\n    erg header: Header = Header { length: 1 };\n    return header.length;\n}\n";
    let root = project(main, HOME, WORK_SAME);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1155]")
            && stderr.contains("write `wire_home::Header` or `wire_work::Header`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0012
#[test]
fn a_type_of_the_program_does_not_hide_an_opened_one() {
    let main = "import { open wire_home };\n\n\"\"\"Header of the program itself.\"\"\"\nstruct Header {\n    \"\"\"Length.\"\"\"\n    length: Int,\n}\n\n\"\"\"Names Header while the program and an opened module declare one.\"\"\"\nverb main() -> Int {\n    erg own: Header = Header { length: 1 };\n    return own.length;\n}\n";
    let root = project(main, HOME, WORK);
    let stderr = rejected(&root);
    assert!(stderr.contains("error[E1155]"), "{stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
#[test]
fn generic_structs_of_one_name_in_two_modules_keep_their_own_instances() {
    let module = |owner: &str, add: i32| {
        format!(
            "\"\"\"Pair of {owner}.\"\"\"\nopen struct Pair[T] {{\n    \"\"\"First.\"\"\"\n    first: T,\n}}\n\n\"\"\"Builds a pair of {owner}.\"\"\"\nopen verb make(abs n: Int) -> Pair[Int] {{\n    return Pair[Int] {{ first: n + {add} }};\n}}\n"
        )
    };
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"Uses a generic pair of each module.\"\"\"\nverb main() -> Int {\n    erg home: wire_home::Pair[Int] = wire_home::make(n: abs 1);\n    erg work: wire_work::Pair[Int] = wire_work::make(n: abs 2);\n    return home.first + work.first;\n}\n";
    let root = project(main, &module("home", 10), &module("work", 20));
    assert_eq!(run_everywhere(&root), 11 + 22);
    let _ = fs::remove_dir_all(root);
}

/// A module with a role `Speaker`, an `Animal` that performs it and a verb that dispatches by it.
fn speaking(owner: &str, add: i32) -> String {
    format!(
        "\"\"\"Role of {owner}.\"\"\"\nopen role Speaker {{\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}}\n\n\
         \"\"\"Animal of {owner}.\"\"\"\nopen struct Animal {{\n    \"\"\"Count.\"\"\"\n    n: Int,\n}}\n\n\
         \"\"\"Animal performs the role of {owner}.\"\"\"\nopen perform Speaker for Animal {{\n    \"\"\"Speaks the count plus {add}.\"\"\"\n    verb speak(abs self: Animal) -> Int {{ return self.n + {add}; }}\n}}\n\n\
         \"\"\"Builds an animal of {owner}.\"\"\"\nopen verb make_animal(abs n: Int) -> Animal {{\n    return Animal {{ n: n }};\n}}\n\n\
         \"\"\"Says through the dynamic role of {owner}.\"\"\"\nopen verb say(abs who: dynamic Speaker) -> Int {{\n    return speak(self: abs who);\n}}\n"
    )
}

/// REQ-MOD-0013
#[test]
fn roles_of_one_name_in_two_modules_are_two_roles_each_dispatched_by_its_own_performers() {
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"Dispatches through each module's Speaker.\"\"\"\nverb main() -> Int {\n    erg a: wire_home::Animal = wire_home::make_animal(n: abs 1);\n    erg b: wire_work::Animal = wire_work::make_animal(n: abs 2);\n    return wire_home::say(who: abs a) + wire_work::say(who: abs b);\n}\n";
    let root = project(main, &speaking("home", 10), &speaking("work", 20));
    assert_eq!(run_everywhere(&root), 11 + 22);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0013, REQ-CG-0012
#[test]
fn one_role_performed_for_two_types_of_one_name_keeps_two_vtables() {
    let animal = "\"\"\"Animal of the work module.\"\"\"\nopen struct Animal {\n    \"\"\"Count.\"\"\"\n    n: Int,\n}\n\n\"\"\"Builds an animal of the work module.\"\"\"\nopen verb make_animal(abs n: Int) -> Animal {\n    return Animal { n: n };\n}\n";
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"Home animals speak with ten added.\"\"\"\nperform wire_home::Speaker for wire_work::Animal {\n    \"\"\"Speaks the count plus thirty.\"\"\"\n    verb speak(abs self: wire_work::Animal) -> Int { return self.n + 30; }\n}\n\n\"\"\"Dispatches the home role over both animals.\"\"\"\nverb main() -> Int {\n    erg a: wire_home::Animal = wire_home::make_animal(n: abs 1);\n    erg b: wire_work::Animal = wire_work::make_animal(n: abs 2);\n    return wire_home::say(who: abs a) + wire_home::say(who: abs b);\n}\n";
    let root = project(main, &speaking("home", 10), animal);
    assert_eq!(run_everywhere(&root), 11 + 32);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0012, REQ-MOD-0013
#[test]
fn an_unqualified_role_that_two_opened_modules_offer_is_ambiguous() {
    let main = "import { open wire_home, open wire_work };\n\n\"\"\"Names Speaker while two opened modules export one.\"\"\"\nverb listen(abs who: dynamic Speaker) -> Int {\n    return 0;\n}\n\n\"\"\"Entry.\"\"\"\nverb main() -> Int {\n    return 0;\n}\n";
    let root = project(main, &speaking("home", 10), &speaking("work", 20));
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1155]")
            && stderr.contains("write `wire_home::Speaker` or `wire_work::Speaker`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0013, REQ-CG-0012
#[test]
fn one_type_performing_two_roles_of_one_name_has_a_vtable_for_each() {
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"A dog of the program.\"\"\"\nstruct Dog {\n    \"\"\"Count.\"\"\"\n    n: Int,\n}\n\n\"\"\"The dog speaks as the home role asks.\"\"\"\nperform wire_home::Speaker for Dog {\n    \"\"\"Speaks the count plus ten.\"\"\"\n    verb speak(abs self: Dog) -> Int { return self.n + 10; }\n}\n\n\"\"\"The dog speaks as the work role asks.\"\"\"\nperform wire_work::Speaker for Dog {\n    \"\"\"Speaks the count plus twenty.\"\"\"\n    verb speak(abs self: Dog) -> Int { return self.n + 20; }\n}\n\n\"\"\"Dispatches the dog through both roles.\"\"\"\nverb main() -> Int {\n    erg dog = Dog { n: 1 };\n    return wire_home::say(who: abs dog) + wire_work::say(who: abs dog);\n}\n";
    let root = project(main, &speaking("home", 10), &speaking("work", 20));
    assert_eq!(run_everywhere(&root), 11 + 21);
    let _ = fs::remove_dir_all(root);
}

/// A type with the name of a type of the language is a type of its own: the program and a module
/// may declare one beside the language's, and a message names each as it is written.
///
/// REQ-TYPE-0026, REQ-TYPE-0027
#[test]
fn a_type_with_the_name_of_a_language_type_is_a_type_of_its_own() {
    let home = "\"\"\"Doc.\"\"\"\nopen struct Item {\n    \"\"\"Doc.\"\"\"\n    n: Int,\n}\n\n\"\"\"Doc.\"\"\"\nverb made(erg n: Int) -> Option[Item] {\n    return Option[Item].Some(Item { n: n });\n}\n\n\"\"\"Doc.\"\"\"\nopen verb number(erg n: Int) -> Int {\n    erg item = made(n: n);\n    return case dat item {\n        Option.Some(found) => found.n,\n        Option.None => 0,\n    };\n}\n";
    let work = "\"\"\"Doc.\"\"\"\nopen struct Buffer {\n    \"\"\"Doc.\"\"\"\n    width: Int,\n}\n\n\"\"\"Doc.\"\"\"\nopen verb buffer(erg n: Int) -> Buffer {\n    return Buffer { width: n };\n}\n";
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"Doc.\"\"\"\nenum Option[T] {\n    \"\"\"Doc.\"\"\"\n    Yes(T, Int),\n    \"\"\"Doc.\"\"\"\n    No,\n}\n\n\"\"\"Doc.\"\"\"\nstruct Arena {\n    \"\"\"Doc.\"\"\"\n    size: Int,\n}\n\n\"\"\"Doc.\"\"\"\nverb main() -> Int {\n    erg choice = Option[Int].Yes(3, 10);\n    erg arena = Arena { size: 20 };\n    erg buffer = wire_work::buffer(n: 100);\n    erg sum = case choice {\n        Option.Yes(one, two) => one + two,\n        Option.No => 0,\n    };\n    return sum + arena.size + buffer.width + wire_home::number(n: 4);\n}\n";
    let root = project(main, home, work);
    assert_eq!(run_everywhere(&root), 137);
    let _ = fs::remove_dir_all(root);
    let mixed = "import wire_work;\n\n\"\"\"Doc.\"\"\"\nstruct Buffer {\n    \"\"\"Doc.\"\"\"\n    size: Int,\n}\n\n\"\"\"Doc.\"\"\"\nverb main() -> Int {\n    erg mixed: Buffer = wire_work::buffer(n: 2);\n    return mixed.size;\n}\n";
    let root = project(mixed, home, work);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1027]")
            && stderr.contains("expected `Buffer`, found `wire_work::Buffer`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

/// The message of a rule that reads the type of a value from its record names that type the way the
/// program spells it, at every depth.
/// REQ-CG-0078, REQ-TYPE-0027, REQ-OWN-0127, REQ-OWN-0128
#[test]
fn a_message_names_the_type_of_a_record_as_the_program_spells_it() {
    let module = "open struct Page { erg bytes: Buffer, }\nopen struct Hold[T] { erg v: T, }\n";
    let taker = "verb take[T](dat v: T) -> Int { return 1; }\n";
    for (verb, message) in [
        (
            "verb act(dat p: wire_home::Page) -> Int { return take[abs wire_home::Page](v: dat p); }",
            "expected `abs wire_home::Page`, found `wire_home::Page`",
        ),
        (
            "verb act(dat p: wire_work::Hold[wire_home::Page]) -> Int { return take[abs wire_work::Hold[wire_home::Page]](v: dat p); }",
            "expected `abs wire_work::Hold[wire_home::Page]`, found `wire_work::Hold[wire_home::Page]`",
        ),
        (
            "verb act(abs h: wire_work::Hold[abs wire_home::Page]) -> Int { erg z = h.v; return 1; }",
            "expected `wire_home::Page`, found `abs wire_home::Page`",
        ),
        (
            "verb act(abs h: wire_work::Hold[abs Page]) -> Int { erg z = h.v; return 1; }",
            "expected `Page`, found `abs Page`",
        ),
    ] {
        let own = "struct Page { n: Int, }";
        let main = format!(
            "import wire_home;\nimport wire_work;\n{own}\n{taker}{verb}\nverb main() -> Int {{ return 0; }}\n"
        );
        let root = project(&main, module, module);
        let check = actus(&root, &["check"]);
        let stderr = String::from_utf8_lossy(&check.stderr);
        assert!(!check.status.success() && stderr.contains(message), "{verb}: {stderr}");
        let _ = fs::remove_dir_all(root);
    }
}

/// Two modules declare a role `Tell`: a message names the role of a `dynamic` participant the way
/// the program spells it.
/// REQ-CG-0078, REQ-TYPE-0027
#[test]
fn a_message_names_the_role_of_a_dynamic_participant_as_the_program_spells_it() {
    let module = "open role Tell { verb tell(abs self: Self) -> Int; }\n";
    let main = "import wire_home;\nimport wire_work;\n\
        verb act(abs t: dynamic wire_home::Tell) -> Int { return tell(self: abs t); }\n\
        verb main() -> Int { return 0; }\n";
    let accepted = project(main, module, module);
    let check = actus(&accepted, &["check"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));

    let rejected = project(&main.replace("tell(self: abs t)", "t"), module, module);
    let check = actus(&rejected, &["check"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(stderr.contains("expected `Int`, found `wire_home::Tell`"), "{stderr}");
    for root in [accepted, rejected] {
        let _ = fs::remove_dir_all(root);
    }
}
