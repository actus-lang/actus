//! What a body, and the callee that reaches it, is named by.

use crate::ast::{Program, RoleId, TopLevelDecl};
use crate::modules::{ModuleResolver, analyze_compilation_plan, build_compilation_plan};
use crate::scratch::ScratchDirectory;
use crate::semantic::SemanticModel;
use crate::semantic::resolutions::CallableId;
use crate::target::TargetSpec;

fn parsed(source: &str) -> Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    crate::parser::parse(tokens).expect("the fixture parses")
}

/// The models of the program `main` and of the modules `modules`, each of one file.
fn models_of(modules: &[(&str, &str)], main: &str) -> Vec<SemanticModel> {
    let root = ScratchDirectory::new("callables").expect("a directory for the modules");
    for (module, source) in modules {
        std::fs::create_dir(root.join(module)).expect("create the module");
        std::fs::write(root.join(module).join(format!("{module}.act")), source)
            .expect("write the module");
    }
    let plan = build_compilation_plan(&parsed(main), &ModuleResolver::new(&*root))
        .expect("the modules are found");
    let target = TargetSpec::host().expect("a host target");
    let analyzed = analyze_compilation_plan(&plan, &target, "llvm").expect("the program is valid");
    analyzed.programs.into_iter().map(|program| program.model).collect()
}

/// `module::verb` of a verb, and `Role::method for type` of a performed method.
fn named(id: &CallableId) -> String {
    match id {
        CallableId::Verb { verb, type_arguments } => {
            let (_, module, name) = verb.declaration_parts().expect("a verb is a declaration");
            let given = type_arguments.iter().map(|held| held.ty.canonical_key());
            let given = given.map(|key| format!("[{key}]")).collect::<String>();
            format!("{module}::{name}{given}")
        }
        CallableId::Performed { method, target } => {
            let role = match method.role.declaration().and_then(|role| role.declaration_parts()) {
                Some((_, module, name)) => format!("{module}::{name}"),
                None => "the language".to_owned(),
            };
            let (_, module, name) =
                target.declaration().declaration_parts().expect("a declared type");
            format!("{role} {} for {module}::{name}", method.name)
        }
    }
}

const CONTRACT: &str = "pack FramePack { erg storage: Array[u8, 8]; layout little; fields { \
     erg a: u16 at 0; erg b: u16 at 16; erg c: u32 at 32; } } \
     serialize NAME from FramePack { layout little; version u16 at 0; \
     payload bytes at 2 length 2; checksum crc32 over 0 .. 4 at 4; } \
     open verb size() -> Int { \
         erg source = FramePack { storage: Array[u8, 8](), }; \
         erg output = Buffer[0]; \
         erg result = frame_encode(value: abs source, output: ins output); \
         return case dat result { Result.Ok(count) => count as Int, Result.Err(_) => 99, }; \
     }";

/// REQ-CG-0089
///
/// Two modules have contracts that the compiler makes `frame_encode` for. Each call in `size`
/// reaches the verb of its own module, and no two bodies of the program have one identity.
#[test]
fn a_verb_of_a_serialization_contract_is_a_verb_of_its_module() {
    let (left, right) = (CONTRACT.replace("NAME", "Frame"), CONTRACT.replace("NAME", "FRAME"));
    let models = models_of(
        &[("left", &left), ("right", &right)],
        "import left; import right; verb main() -> Int { return left::size() + right::size(); }",
    );
    let bodies = models.iter().flat_map(|model| &model.unit_facts.bodies);
    let mut names = bodies.map(|body| named(&body.id)).collect::<Vec<_>>();
    names.sort();
    let made = ["decode", "encode", "migrate", "validate"];
    let mut expected = vec!["<root>::main".to_owned()];
    for module in ["left", "right"] {
        expected.extend(made.map(|action| format!("{module}::frame_{action}")));
        expected.push(format!("{module}::size"));
    }
    assert_eq!(names, expected);
}

/// REQ-CG-0089
#[test]
fn the_drop_contract_is_a_method_of_a_role_of_the_language() {
    let models = models_of(
        &[],
        "role Say { verb say(abs self: Self) -> Int; } struct Token { id: Int, } \
         perform Say for Token { verb say(abs self: Token) -> Int { return self.id; } } \
         perform Drop for Token { verb drop(ins self: Token) { println(int: self.id); } } \
         verb main() -> Int { erg token = Token { id: 1, }; return say(self: abs token); }",
    );
    let names = models[0].unit_facts.bodies.iter().map(|body| named(&body.id)).collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "<root>::Say say for <root>::Token",
            "the language drop for <root>::Token",
            "<root>::main"
        ]
    );
}

/// REQ-CG-0089
///
/// The parser knows the role of the language, and nothing else is one.
#[test]
fn only_drop_is_a_role_of_the_language() {
    let program = parsed(
        "perform Drop for Token { } perform Say for Token { } perform left::Drop for Token { }",
    );
    let roles = program.declarations.iter().map(|declaration| match declaration {
        TopLevelDecl::Perform(perform) => perform.role,
        _ => panic!("the fixture declares performances"),
    });
    assert_eq!(roles.collect::<Vec<_>>(), [Some(RoleId::Drop), None, None]);
}
