//! What the analysis records of the calls and the variants of a program, read back from the analysis
//! of whole programs (REQ-CG-0090 to REQ-CG-0092).

use crate::ast::{DeclarationIdentity, HeldType, Node, NodeId, Owner, Role, RoleId, TypeId};
use crate::semantic::errors::RealtimeError;
use crate::semantic::{Analysis, SemanticErrorKind, analyze_program};

use super::{
    CallableId, Callee, ConsoleForm, ConsoleStream, LanguageAction, Resolution, ResolvedCall,
    ResolvedVariant,
};

/// A program that the analysis accepted, with its source.
pub(super) struct Judged {
    source: &'static str,
    pub(super) analysis: Analysis,
}

pub(super) fn judged(source: &'static str) -> Judged {
    let analysis = analyze_program(&program(source)).expect("the program is accepted");
    Judged { source, analysis }
}

fn program(source: &str) -> crate::ast::Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    crate::parser::parse(tokens).expect("the fixture parses")
}

impl Judged {
    pub(super) fn owner(&self, name: &str) -> Owner<'_> {
        let mut owners = self.analysis.program().owners();
        owners.find(|owner| owner.name == name).expect("the program has the owner")
    }

    /// The first expression or pattern of the owner `name` that is written `text`.
    pub(super) fn node(&self, name: &str, text: &str) -> NodeId {
        let mut found = None;
        self.owner(name).for_each_node(|node| {
            let span = match node {
                Node::Expression(expression) => expression.span(),
                Node::Pattern(crate::ast::Pattern::Variant { span, .. }) => *span,
                _ => return,
            };
            if found.is_none() && &self.source[span.start..span.end] == text {
                found = Some(node.id());
            }
        });
        found.unwrap_or_else(|| panic!("no node `{text}` in `{name}`"))
    }

    /// What the node of the owner `name` that is written `text` names.
    pub(super) fn named(&self, name: &str, text: &str) -> Resolution {
        let body = self.analysis.resolutions().body(self.owner(name).id).expect("a judged owner");
        body.of_node(self.node(name, text)).expect("the node names something").clone()
    }

    pub(super) fn call(&self, name: &str, text: &str) -> ResolvedCall {
        match self.named(name, text) {
            Resolution::Call(call) => call,
            Resolution::Variant(variant) => panic!("`{text}` names {variant:?}"),
        }
    }

    pub(super) fn variant(&self, name: &str, text: &str) -> ResolvedVariant {
        match self.named(name, text) {
            Resolution::Variant(variant) => variant,
            Resolution::Call(call) => panic!("`{text}` names {call:?}"),
        }
    }

    /// The action of the language that the call names, and its parameters.
    fn action(&self, name: &str, text: &str) -> (LanguageAction, Vec<usize>) {
        let ResolvedCall { callee, parameters } = self.call(name, text);
        let Callee::Language(action) = callee else { panic!("`{text}` names {callee:?}") };
        (action, parameters)
    }

    fn callee(&self, name: &str, text: &str) -> String {
        described(&self.call(name, text).callee)
    }
}

/// The names of the declarations that `callee` names, with its form.
fn described(callee: &Callee) -> String {
    let role = |role: RoleId| role.declaration().map_or("the language", declared);
    match callee {
        Callee::Callable(CallableId::Verb { verb, type_arguments }) => {
            let given = type_arguments.iter().map(|held| format!("[{}]", type_name(held.ty)));
            format!("{}{}", declared(*verb), given.collect::<String>())
        }
        Callee::Callable(CallableId::Performed { method, target }) => {
            format!("{} of {} for {}", method.name, role(method.role), type_name(*target))
        }
        Callee::Bound { method, parameter } => {
            format!("{} of {} that bounds {}", method.name, role(method.role), declared(*parameter))
        }
        Callee::Dynamic { method } => format!("{} of a dynamic {}", method.name, role(method.role)),
        Callee::Language(action) => format!("{action:?}"),
    }
}

fn declared(declaration: crate::ast::DeclarationId) -> &'static str {
    match declaration.identity() {
        DeclarationIdentity::Builtin { name } => name,
        other => other.declared_name().expect("the declaration has a name"),
    }
}

fn type_name(ty: TypeId) -> &'static str {
    declared(ty.declaration())
}

/// Every form of callee that a program can name without the standard library.
pub(super) const CALLEES: &str = "struct Page { n: Int, } struct Card { n: Int, }
role Say { verb say(abs self: Self, erg by: Int, erg to: Int) -> Int; }
perform Say for Page {
    verb say(abs self: Page, erg by: Int, erg to: Int) -> Int { return self.n + by; }
    verb more(abs self: Page) -> Int { return self.n; }
}
perform Say for Card {
    verb say(abs self: Card, erg by: Int, erg to: Int) -> Int { return self.n - by; }
}
verb add(erg left: Int, erg right: Int) -> Int { return left + right; }
verb turn(erg by: Int, erg back: Bool) -> Int { return if back { -by } else { by }; }
verb first[T, U](dat a: T, dat b: U) -> T { return a; }
verb inner[V: Say](abs v: V) -> Int { return first(a: say(self: abs v, by: 1, to: 2), b: true); }
verb pass[W](dat w: W) -> W { return first(a: dat w, b: 1u8); }
verb any(abs d: dynamic Say) -> Int { return say(self: abs d, to: 1, by: 2); }
verb main() -> Int {
    erg page = Page { n: 1, }; erg card = Card { n: 2, };
    erg kept = pass(w: Card { n: 3, });
    erg sum = add(right: 1, left: 2) + turn(3, true);
    return sum + say(self: abs page, by: 1, to: 2) + say(self: abs card, to: 1, by: 2)
        + more(self: abs page) + inner(v: abs page) + any(d: abs card) + kept.n;
}";

/// REQ-CG-0090, REQ-CG-0091
#[test]
fn a_call_names_its_callee_and_the_parameter_of_each_argument() {
    let judged = judged(CALLEES);
    let call = |owner, text| {
        let call = judged.call(owner, text);
        (described(&call.callee), call.parameters)
    };
    assert_eq!(call("main", "add(right: 1, left: 2)"), ("add".to_owned(), vec![1, 0]));
    assert_eq!(call("main", "turn(3, true)"), ("turn".to_owned(), vec![0, 1]));
    let page = call("main", "say(self: abs page, by: 1, to: 2)");
    assert_eq!(page, ("say of Say for Page".to_owned(), vec![0, 1, 2]));
    let card = call("main", "say(self: abs card, to: 1, by: 2)");
    assert_eq!(card, ("say of Say for Card".to_owned(), vec![0, 2, 1]));
    let more = call("main", "more(self: abs page)");
    assert_eq!(more, ("more of Say for Page".to_owned(), vec![0]));
    let dynamic = call("any", "say(self: abs d, to: 1, by: 2)");
    assert_eq!(dynamic, ("say of a dynamic Say".to_owned(), vec![0, 2, 1]));
    let bound = call("inner", "say(self: abs v, by: 1, to: 2)");
    assert_eq!(bound, ("say of Say that bounds V".to_owned(), vec![0, 1, 2]));
}

/// A generic verb is named with what the call gives its type parameters: types, and the type
/// parameters of the verb that calls it.
/// REQ-CG-0091
#[test]
fn a_call_of_a_generic_verb_names_its_type_arguments() {
    let judged = judged(CALLEES);
    assert_eq!(judged.callee("main", "inner(v: abs page)"), "inner[Page]");
    assert_eq!(judged.callee("main", "pass(w: Card { n: 3, })"), "pass[Card]");
    assert_eq!(judged.callee("pass", "first(a: dat w, b: 1u8)"), "first[W][u8]");
    let nested = "first(a: say(self: abs v, by: 1, to: 2), b: true)";
    assert_eq!(judged.callee("inner", nested), "first[Int][Bool]");
}

const ACTIONS: &str = "struct Page { n: Int, erg b: Buffer, } struct Mark { n: Int, }
verb make() -> Page { return Page { n: 1, b: Buffer[2], }; }
verb bytes[T](abs of: T) -> u64 { return size_of[T](); }
verb main() -> Int {
    erg b: Buffer = Buffer[4]; erg text = \"t\"; erg mark = Mark { n: 1, }; erg cells = Array[Int, 3]();
    append(byte: 1u8, handle: ins b); append(ins b, 2u8);
    erg sum = crc32(end: 2, buffer: abs b, start: 0) as Int + buffer_length(abs b);
    erg same = crc32_matches(expected: 4, buffer: abs b, start: 0, end: 1);
    print(string: abs text); println(int: sum); eprint(bool: true); eprintln(buffer: abs b);
    println(byte: 7); println(value: 8); println(format: \"{}\", int: 9); print(format: \"{}\", bool: true);
    abs part = ref raw_slice(length: 1, buffer: abs b, start: 0);
    erg twice = copy(value: sum); drop(make()); flush();
    println(int: align_of[Mark]()); println(int: bytes(of: abs mark));
    return twice + cells[0] + same;
}";

/// REQ-CG-0090, REQ-CG-0091
#[test]
fn a_call_of_an_action_of_the_language_names_it() {
    use LanguageAction::{Append, BufferLength, Crc32, Crc32Matches, MakeArray, RawSlice};
    let judged = judged(ACTIONS);
    let action = |text| judged.action("main", text);
    assert_eq!(action("Array[Int, 3]()"), (MakeArray, vec![]));
    assert_eq!(action("append(byte: 1u8, handle: ins b)"), (Append, vec![1, 0]));
    assert_eq!(action("append(ins b, 2u8)"), (Append, vec![0, 1]));
    assert_eq!(action("crc32(end: 2, buffer: abs b, start: 0)"), (Crc32, vec![2, 0, 1]));
    assert_eq!(action("buffer_length(abs b)"), (BufferLength, vec![0]));
    let matches = action("crc32_matches(expected: 4, buffer: abs b, start: 0, end: 1)");
    assert_eq!(matches, (Crc32Matches, vec![3, 0, 1, 2]));
    let slice = action("raw_slice(length: 1, buffer: abs b, start: 0)");
    assert_eq!(slice, (RawSlice, vec![2, 0, 1]));
    assert_eq!(action("copy(value: sum)"), (LanguageAction::Copy, vec![0]));
    assert_eq!(action("drop(make())"), (LanguageAction::Drop, vec![0]));
    assert_eq!(action("flush()"), (LanguageAction::Flush, vec![]));
    assert_eq!(judged.callee("main", "make()"), "make");
}

/// REQ-CG-0091
#[test]
fn a_console_action_says_its_stream_its_line_and_its_form() {
    let judged = judged(ACTIONS);
    let printed = |text| match judged.action("main", text) {
        (LanguageAction::Print { stream, newline, form }, parameters) => {
            (stream, newline, form, parameters.len())
        }
        (other, _) => panic!("`{text}` names {other:?}"),
    };
    let (output, error) = (ConsoleStream::Output, ConsoleStream::Error);
    assert_eq!(printed("print(string: abs text)"), (output, false, ConsoleForm::String, 1));
    assert_eq!(printed("println(int: sum)"), (output, true, ConsoleForm::Int, 1));
    assert_eq!(printed("eprint(bool: true)"), (error, false, ConsoleForm::Bool, 1));
    assert_eq!(printed("eprintln(buffer: abs b)"), (error, true, ConsoleForm::Buffer, 1));
    assert_eq!(printed("println(byte: 7)"), (output, true, ConsoleForm::Byte, 1));
    assert_eq!(printed("println(value: 8)"), (output, true, ConsoleForm::Value, 1));
    let formatted = printed("println(format: \"{}\", int: 9)");
    assert_eq!(formatted, (output, true, ConsoleForm::FormattedInt, 2));
    let formatted = printed("print(format: \"{}\", bool: true)");
    assert_eq!(formatted, (output, false, ConsoleForm::FormattedBool, 2));
}

/// The type that `size_of` and `align_of` are given is part of the action; in a generic verb it can
/// be its type parameter.
/// REQ-CG-0091
#[test]
fn a_measuring_action_names_the_type_that_it_is_given() {
    let judged = judged(ACTIONS);
    let measured = |owner, text| match judged.action(owner, text).0 {
        LanguageAction::SizeOf(HeldType { ty, .. }) => ("size", type_name(ty)),
        LanguageAction::AlignOf(HeldType { ty, .. }) => ("alignment", type_name(ty)),
        other => panic!("`{text}` names {other:?}"),
    };
    assert_eq!(measured("main", "align_of[Mark]()"), ("alignment", "Mark"));
    assert_eq!(measured("bytes", "size_of[T]()"), ("size", "T"));
}

/// REQ-CG-0091
#[test]
fn a_placement_names_its_arena_and_its_value() {
    let judged = judged(
        "verb main() -> Int { erg arena = Arena[64](); \
         abs held = ref place(value: dat Buffer[2], arena: ins arena); return 0; }",
    );
    let placed = judged.action("main", "place(value: dat Buffer[2], arena: ins arena)");
    assert_eq!(placed, (LanguageAction::Place, vec![1, 0]));
    assert_eq!(judged.action("main", "Arena[64]()"), (LanguageAction::MakeArena, vec![]));
}

pub(super) const VARIANTS: &str = "enum Shape { Dot, Box { wide: Int, high: Int, }, Pair(Void, Int), }
verb wide(dat shape: Shape) -> Int {
    return case dat shape {
        Shape.Box(high: h, wide: w) => w - h, Shape.Pair(n) => n, Shape.Dot => 0,
    };
}
verb pick(erg c: Bool) -> Result[Int, Int] {
    return Ok(if c { return Ok(1); } else { return Err(2); });
}
verb main() -> Int {
    erg found = Option[Int].Some(5); erg none = Option[Int].None;
    erg sum = case found { Option.Some(v) => v, Option.None => 0, };
    erg more = case none { Option.Some(v) => v, Option.None => 0, };
    return sum + more + wide(shape: dat Shape.Box(high: 1, wide: 2)) + wide(shape: dat Shape.Pair(3));
}";

/// REQ-CG-0092
#[test]
fn a_constructor_and_a_pattern_name_the_place_of_the_variant_and_not_its_tag() {
    let judged = judged(VARIANTS);
    // `Some` is declared first and has the tag 1.
    for (text, place, slots) in [
        ("Option[Int].Some(5)", 0, vec![0]),
        ("Option[Int].None", 1, vec![]),
        ("Option.Some(v)", 0, vec![0]),
        ("Option.None", 1, vec![]),
    ] {
        let named = judged.variant("main", text);
        assert_eq!((type_name(named.enum_type), named.variant), ("Option", place), "{text}");
        assert_eq!(named.slots, slots, "{text}");
        assert_eq!(type_name(named.enum_type.arguments()[0].ty), "Int", "{text}");
    }
}

/// A slot is named by its place among all the slots that the variant declares: also after a slot
/// that holds nothing, and whatever the order of the names is.
/// REQ-CG-0092
#[test]
fn an_argument_and_a_sub_pattern_name_the_slot_that_they_stand_for() {
    let judged = judged(VARIANTS);
    let named = |owner, text| {
        let named = judged.variant(owner, text);
        (named.variant, named.slots)
    };
    assert_eq!(named("main", "Shape.Box(high: 1, wide: 2)"), (1, vec![1, 0]));
    assert_eq!(named("wide", "Shape.Box(high: h, wide: w)"), (1, vec![1, 0]));
    assert_eq!(named("main", "Shape.Pair(3)"), (2, vec![1]));
    assert_eq!(named("wide", "Shape.Pair(n)"), (2, vec![1]));
    assert_eq!(named("wide", "Shape.Dot"), (0, vec![]));
}

/// A constructor whose argument leaves the verb hands nothing over and still names its enum.
/// REQ-CG-0092
#[test]
fn a_constructor_that_control_leaves_names_its_enum() {
    let judged = judged(VARIANTS);
    let left = "Ok(if c { return Ok(1); } else { return Err(2); })";
    for (text, place) in [(left, 0), ("Ok(1)", 0), ("Err(2)", 1)] {
        let named = judged.variant("pick", text);
        assert_eq!((type_name(named.enum_type), named.variant), ("Result", place), "{text}");
        assert_eq!(named.slots, [0], "{text}");
    }
}

/// The record is made when the arguments are bound to the parameters. What the callee itself says is
/// judged before: that it gives no value, its effects, and that it is the verb that calls it.
/// REQ-CG-0090
#[test]
fn what_a_callee_declares_is_judged_before_the_labels_of_its_arguments() {
    let fault = |source| analyze_program(&program(source)).expect_err("a wrong label").kind;
    let void = fault(
        "verb note(erg n: Int) { println(int: n); } \
         verb main() -> Int { erg x = note(m: 3); return 0; }",
    );
    assert!(matches!(void, SemanticErrorKind::VoidValue { .. }), "{void:?}");
    let effect = fault(
        "meta effect(\"filesystem\") verb save(erg n: Int) -> Int { return n; } \
         verb main() -> Int { return save(m: 3); }",
    );
    assert!(matches!(effect, SemanticErrorKind::UndeclaredEffect { .. }), "{effect:?}");
    let recursive = fault(
        "meta realtime verb spin(erg n: Int) -> Int { return spin(m: n); } \
         verb main() -> Int { return spin(n: 3); }",
    );
    let expected = SemanticErrorKind::Realtime(RealtimeError::UnboundedRecursion);
    assert_eq!(recursive, expected);
}

/// REQ-CG-0091
#[test]
fn a_callee_of_every_form_has_one_signature() {
    let judged = judged(CALLEES);
    let signature = |owner, text| {
        let callee = judged.call(owner, text).callee;
        let signature = judged.analysis.callees.signature_of(&callee).expect("it is declared");
        let parameters = signature.params.iter();
        let roles = parameters.map(|(name, role, ty)| format!("{role:?} {name}: {ty}"));
        let result = signature.return_type_name.as_ref().map(|result| result.to_string());
        (roles.collect::<Vec<_>>().join(", "), result.expect("it gives a value"))
    };
    let shown = |parameters: &str, result: &str| (parameters.to_owned(), result.to_owned());
    let own = shown("Erg by: Int, Erg back: Bool", "Int");
    assert_eq!(signature("main", "turn(3, true)"), own);
    let generic = signature("pass", "first(a: dat w, b: 1u8)");
    assert_eq!(generic, shown("Dat a: W, Dat b: u8", "W"));
    let performed = signature("main", "say(self: abs page, by: 1, to: 2)");
    assert_eq!(performed, shown("Abs self: Page, Erg by: Int, Erg to: Int", "Int"));
    let bound = signature("inner", "say(self: abs v, by: 1, to: 2)");
    assert_eq!(bound, shown("Abs self: V, Erg by: Int, Erg to: Int", "Int"));
    let dynamic = signature("any", "say(self: abs d, to: 1, by: 2)");
    assert_eq!(dynamic, shown("Abs self: Say, Erg by: Int, Erg to: Int", "Int"));
}

/// An action with fixed parameters has a signature; one whose parameters take the types of what
/// they are given has the roles of its parameters.
/// REQ-CG-0091, REQ-CG-0094
#[test]
fn an_action_of_the_language_has_the_roles_of_its_parameters() {
    let analysis = judged(ACTIONS).analysis;
    let signature = |action| analysis.callees.signature_of(&Callee::Language(action));
    let slice = signature(LanguageAction::RawSlice).expect("its parameters have one type each");
    assert_eq!(slice.params.len(), LanguageAction::RawSlice.roles().len());
    assert_eq!(slice.return_type_name.as_ref().map(|ty| ty.to_string()).as_deref(), Some("Buffer"));
    assert!(signature(LanguageAction::Flush).is_some_and(|flush| flush.return_type_name.is_none()));
    assert!(signature(LanguageAction::Copy).is_none());
    assert_eq!(LanguageAction::Copy.roles(), [Some(Role::Abs)]);
    assert_eq!(LanguageAction::Place.roles(), [Some(Role::Ins), Some(Role::Dat)]);
}
