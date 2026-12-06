use super::DeclarationRegistry;
use crate::ast::DeclarationIdentity;

/// A registry of three modules that each declare a constant `SLOTS`: `left` (3),
/// `right` (4) and the root program (9). The returned program is `left`, whose
/// struct names its own `SLOTS`, annotated.
fn registry_of_three_slots(left_source: &str) -> crate::ast::Program {
    let parse = |source: &str| {
        crate::session::parse_source(None, std::path::Path::new("fixture.act"), source)
            .program()
            .expect("the source parses")
    };
    let mut registry = DeclarationRegistry::default();
    let mut left = parse(left_source);
    registry.register_program("app", "left", &left);
    registry.register_program("app", "right", &parse("open const SLOTS: Usize = 4;"));
    registry.register_program(
        "app",
        super::ROOT_MODULE_PATH,
        &parse("const SLOTS: Usize = 9; import left; import right;"),
    );
    registry.annotate_program_headers("left", &mut left);
    left
}

fn field_capacity(program: &crate::ast::Program) -> (String, Option<DeclarationIdentity>) {
    let crate::ast::TopLevelDecl::Struct(definition) = program
        .declarations
        .iter()
        .find(|d| matches!(d, crate::ast::TopLevelDecl::Struct(_)))
        .expect("a struct")
    else {
        panic!("expected a struct")
    };
    let capacity = &definition.fields[0].ty.arguments[1];
    (capacity.name.clone(), capacity.resolved_identity().cloned())
}

const LEFT_CELLS: &str =
    "open const SLOTS: Usize = 3; open struct Cells { erg items: Array[Int, SLOTS], }";

/// REQ-MOD-0014, BUG-0193
#[test]
fn a_capacity_holds_the_value_of_the_constant_of_its_own_module() {
    let (name, identity) = field_capacity(&registry_of_three_slots(LEFT_CELLS));
    assert_eq!(name, "3");
    assert_eq!(identity, Some(DeclarationIdentity::Const { value: "3".to_owned() }));
}

/// REQ-MOD-0014
#[test]
fn a_capacity_follows_the_constants_its_initializer_names_in_its_own_module() {
    let source = "open const BASE: Usize = 2; open const SLOTS: Usize = BASE * 3 + 1; open struct Cells { erg items: Array[Int, SLOTS], }";
    assert_eq!(field_capacity(&registry_of_three_slots(source)).0, "7");
}

/// REQ-MOD-0014
#[test]
fn a_capacity_holds_the_value_even_when_it_is_no_valid_capacity() {
    for (constant, value) in [
        ("open const SLOTS: Int = 3;", "3"),
        ("open const SLOTS: Usize = 0;", "0"),
        ("open const SLOTS: Usize = 1 - 2;", "-1"),
    ] {
        let source = format!("{constant} open struct Cells {{ erg items: Array[Int, SLOTS], }}");
        assert_eq!(field_capacity(&registry_of_three_slots(&source)).0, value, "{constant}");
    }
}

/// REQ-MOD-0014
#[test]
fn a_capacity_whose_constant_has_no_value_stays_as_written() {
    let source =
        "open const SLOTS: Usize = SLOTS + 1; open struct Cells { erg items: Array[Int, SLOTS], }";
    assert_eq!(field_capacity(&registry_of_three_slots(source)).0, "SLOTS");
}

/// REQ-MOD-0014, BUG-0193
#[test]
fn a_pack_offset_holds_the_value_of_the_constant_of_its_own_module() {
    let source = "open const SLOTS: Usize = 3; open const HI: u16 = 8; open pack Frame { erg storage: u16; layout little; fields { erg lo: u8 at 0; erg hi: u8 at HI; } }";
    let program = registry_of_three_slots(source);
    let crate::ast::TopLevelDecl::Pack(pack) = program
        .declarations
        .iter()
        .find(|declaration| matches!(declaration, crate::ast::TopLevelDecl::Pack(_)))
        .expect("a pack")
    else {
        panic!("expected a pack")
    };
    assert_eq!((pack.fields[1].offset, pack.fields[1].offset_name.as_deref()), (8, None));
}
