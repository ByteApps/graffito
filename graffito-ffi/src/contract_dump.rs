//! Golden interface dump: a deterministic text listing of every exported type,
//! field, variant, function and method, read from the UniFFI metadata that
//! the built library embeds. Included (via `#[path]`) by the `contract-dump`
//! binary and by the drift test; not part of the shipped library.
//!
//! Format (one item per block, blocks sorted by kind then name; fields,
//! variants and parameters in declaration order, methods by name):
//!
//! ```text
//! contract_version 1
//! record HomeView
//!   address_qr: QrMatrix
//! enum Route
//!   Onboarding
//!   Foo(v1: String, v2: Secret)
//! object GraffitoApp
//!   constructor new_fixture(name: String) -> GraffitoApp throws GraffitoError
//!   method home() -> HomeView
//! trait AppListener
//!   method changed(sections: Vec<ViewSection>)
//! fn contract_version() -> u32
//! custom Secret = SecretText
//! ```

use std::fmt::Write;
use uniffi_meta::{FieldMetadata, FnParamMetadata, Metadata, Type, VariantMetadata};

fn ty(t: &Type) -> String {
    match t {
        Type::UInt8 => "u8".into(),
        Type::Int8 => "i8".into(),
        Type::UInt16 => "u16".into(),
        Type::Int16 => "i16".into(),
        Type::UInt32 => "u32".into(),
        Type::Int32 => "i32".into(),
        Type::UInt64 => "u64".into(),
        Type::Int64 => "i64".into(),
        Type::Float32 => "f32".into(),
        Type::Float64 => "f64".into(),
        Type::Boolean => "bool".into(),
        Type::String => "String".into(),
        Type::Bytes => "Vec<u8>".into(),
        Type::Object { name, .. }
        | Type::Record { name, .. }
        | Type::Enum { name, .. }
        | Type::CallbackInterface { name, .. }
        | Type::Custom { name, .. } => name.clone(),
        Type::Optional { inner_type } => format!("Option<{}>", ty(inner_type)),
        Type::Sequence { inner_type } => format!("Vec<{}>", ty(inner_type)),
        Type::Box { inner_type } => ty(inner_type),
        Type::Map { key_type, value_type } => format!("Map<{}, {}>", ty(key_type), ty(value_type)),
        other => format!("{other:?}"),
    }
}

/// Named fields as `name: Type`; positional (tuple) fields as just `Type`.
fn field(f: &FieldMetadata) -> String {
    if f.name.is_empty() {
        ty(&f.ty)
    } else {
        format!("{}: {}", f.name, ty(&f.ty))
    }
}

fn fields(fs: &[FieldMetadata]) -> String {
    fs.iter().map(field).collect::<Vec<_>>().join(", ")
}

fn params(ps: &[FnParamMetadata]) -> String {
    ps.iter().map(|p| format!("{}: {}", p.name, ty(&p.ty))).collect::<Vec<_>>().join(", ")
}

fn sig(name: &str, inputs: &[FnParamMetadata], ret: &Option<Type>, throws: &Option<Type>) -> String {
    let mut s = format!("{name}({})", params(inputs));
    if let Some(r) = ret {
        write!(s, " -> {}", ty(r)).unwrap();
    }
    if let Some(t) = throws {
        write!(s, " throws {}", ty(t)).unwrap();
    }
    s
}

fn variant(v: &VariantMetadata) -> String {
    if v.fields.is_empty() {
        v.name.clone()
    } else {
        format!("{}({})", v.name, fields(&v.fields))
    }
}

/// The dump for the metadata of a built library; `contract_version` is the
/// shell's `CONTRACT_VERSION`.
pub fn dump(mut items: Vec<Metadata>, contract_version: u32) -> String {
    items.sort();
    items.dedup();
    let mut out = format!("contract_version {contract_version}\n");
    // (sort key, text) so the order does not depend on the metadata's own.
    let mut blocks: Vec<(String, String)> = Vec::new();
    for m in &items {
        match m {
            Metadata::Record(r) => {
                let mut b = format!("record {}\n", r.name);
                for f in &r.fields {
                    writeln!(b, "  {}", field(f)).unwrap();
                }
                blocks.push((format!("1 {}", r.name), b));
            }
            Metadata::Enum(e) => {
                let kind = if e.shape.is_error() { "error" } else { "enum" };
                let mut b = format!("{kind} {}\n", e.name);
                for v in &e.variants {
                    writeln!(b, "  {}", variant(v)).unwrap();
                }
                blocks.push((format!("2 {}", e.name), b));
            }
            Metadata::CustomType(c) => {
                blocks.push((format!("3 {}", c.name), format!("custom {} = {}\n", c.name, ty(&c.builtin))));
            }
            Metadata::Object(o) => {
                let kind = match o.imp {
                    uniffi_meta::ObjectImpl::Struct => "object",
                    uniffi_meta::ObjectImpl::Trait(_) => "trait",
                };
                let mut b = format!("{kind} {}\n", o.name);
                let mut lines: Vec<(String, String)> = Vec::new();
                for m in &items {
                    match m {
                        Metadata::Constructor(c) if c.self_name == o.name => {
                            let s = sig(&c.name, &c.inputs, &Some(Type::Object {
                                module_path: String::new(),
                                name: o.name.clone(),
                                imp: o.imp,
                            }), &c.throws);
                            lines.push((format!("0 {}", c.name), format!("  constructor {s}\n")));
                        }
                        Metadata::Method(me) if me.self_name == o.name => {
                            let s = sig(&me.name, &me.inputs, &me.return_type, &me.throws);
                            lines.push((format!("1 {}", me.name), format!("  method {s}\n")));
                        }
                        // Foreign-implemented trait: keep declaration order.
                        Metadata::TraitMethod(t) if t.trait_name == o.name => {
                            let s = sig(&t.name, &t.inputs, &t.return_type, &t.throws);
                            lines.push((format!("2 {:04}", t.index), format!("  method {s}\n")));
                        }
                        _ => {}
                    }
                }
                lines.sort();
                for (_, l) in lines {
                    b.push_str(&l);
                }
                blocks.push((format!("4 {}", o.name), b));
            }
            Metadata::CallbackInterface(c) => {
                let mut b = format!("callback {}\n", c.name);
                let mut lines: Vec<(u32, String)> = Vec::new();
                for m in &items {
                    if let Metadata::TraitMethod(t) = m {
                        if t.trait_name == c.name {
                            let s = sig(&t.name, &t.inputs, &t.return_type, &t.throws);
                            lines.push((t.index, format!("  method {s}\n")));
                        }
                    }
                }
                lines.sort();
                for (_, l) in lines {
                    b.push_str(&l);
                }
                blocks.push((format!("5 {}", c.name), b));
            }
            Metadata::Func(f) => {
                blocks.push((
                    format!("6 {}", f.name),
                    format!("fn {}\n", sig(&f.name, &f.inputs, &f.return_type, &f.throws)),
                ));
            }
            _ => {}
        }
    }
    blocks.sort();
    for (_, b) in blocks {
        out.push_str(&b);
    }
    out
}

/// Metadata of the library file at `path` (static lib, dylib, so, or an
/// executable that links the bridge).
pub fn metadata_of(path: &std::path::Path) -> anyhow::Result<Vec<Metadata>> {
    uniffi_bindgen::macro_metadata::extract_from_bytes(&std::fs::read(path)?)
}
