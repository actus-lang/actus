# Module diagnostics

Common module errors include:

- a directory without its canonical facade;
- a facade that names a missing sibling;
- an import of a child module that its parent facade does not open (`E1108`);
- an import path that names a declaration or a file instead of a module
  (`E1158`), or a name the module does not have (`E1100`);
- a selection of a name the module does not export, or of one name twice
  (`E1159`);
- an unknown or private declaration in an external signature;
- duplicate declarations or exports;
- a source root or package path that does not match the manifest.

Start with the first reported module path and verify the filesystem shape. Then
check the canonical facade and its exports. The compiler should report the
module boundary directly; do not solve the error by changing ownership roles,
copying declarations, or making unrelated symbols public.
