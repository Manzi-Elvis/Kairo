//! Emits textual LLVM IR for a restricted subset of Kairo: Int/Bool/
//! String, structs, enums (incl. match, via HIR's IsVariant/
//! VariantField desugaring), arrays, ?, arithmetic, comparisons,
//! user functions (with recursion), if/while, and print. Modules
//! work too, since the CLI shares one loader-based `compile()` across
//! run, check, and build.
//!
//! Known limitations of this pass:
//! - A function whose body doesn't explicitly return on every path
//!   gets a trailing default return rather than the interpreter's
//!   Unit-mismatch behavior.
//! - All heap allocations (Strings, structs, enums, arrays) are
//!   leaked via malloc — no free, refcounting, or GC yet.
//! - Struct, enum, and array equality (`==`/`!=`) are not yet
//!   implemented: comparing heap pointers natively would compare
//!   addresses, not values, diverging from the interpreter's
//!   structural equality — so all three are rejected outright.
//! - Every enum shares one physical LLVM type (tag + opaque payload
//!   pointer); every array shares one physical LLVM type (length +
//!   opaque element-buffer pointer). Out-of-bounds array access
//!   prints a message and calls `exit(1)` rather than invoking
//!   undefined behavior.
//! - `?` early-returns the whole Err enum value directly, relying on
//!   every enum sharing the same physical LLVM type — no cast is
//!   needed even though the function's declared return type differs
//!   by Kairo-level enum name, since the type checker already
//!   guarantees it's the same enum as the `?`'d expression's type.

const DIV_MSG: &str = "division by zero";
use kairo_ast::{BinaryOp, Param, UnaryOp};
use kairo_builtins::{BType, Builtin};
use kairo_hir::{HExpr, HFunctionDecl, HProgram, HStmt};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodegenError {
    UnsupportedType(String),
    UnsupportedFeature(String),
    UndefinedVariable(String),
    UndefinedFunction(String),
    NoMainFunction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LType {
    Int,
    Float,
    I1,
    Str,
    Struct(String),
    Enum(String),
    Array(Box<LType>),
    Void,
}

impl LType {
    fn llvm(&self) -> String {
        match self {
            LType::Int => "i64".to_string(),
            LType::Float => "double".to_string(),
            LType::I1 => "i1".to_string(),
            LType::Str => "i8*".to_string(),
            LType::Struct(name) => format!("%{name}*"),
            LType::Enum(_) => "%__kairo_enum*".to_string(),
            LType::Array(_) => "%__kairo_array*".to_string(),
            LType::Void => "void".to_string(),
        }
    }

    fn from_name(
        name: &str,
        struct_names: &HashSet<String>,
        enum_names: &HashSet<String>,
    ) -> Result<Self, CodegenError> {
        match name {
            "Int" => Ok(LType::Int),
            "Float" => Ok(LType::Float),
            "Bool" => Ok(LType::I1),
            "String" => Ok(LType::Str),
            other if struct_names.contains(other) => Ok(LType::Struct(other.to_string())),
            other if enum_names.contains(other) => Ok(LType::Enum(other.to_string())),
            other => Err(CodegenError::UnsupportedType(other.to_string())),
        }
    }
}

struct FnSig {
    params: Vec<LType>,
    ret: LType,
}

type StructTable = HashMap<String, Vec<(String, LType)>>;
type EnumTable = HashMap<String, Vec<(String, Vec<(String, LType)>)>>;

pub fn generate(program: &HProgram) -> Result<String, CodegenError> {
    if !program.functions.iter().any(|f| f.name == "main") {
        return Err(CodegenError::NoMainFunction);
    }

    let struct_names: HashSet<String> = program.structs.iter().map(|s| s.name.clone()).collect();
    let enum_names: HashSet<String> = program.enums.iter().map(|e| e.name.clone()).collect();

    let mut struct_types: StructTable = HashMap::new();
    for s in &program.structs {
        let mut fields = Vec::new();
        for f in &s.fields {
            fields.push((
                f.name.clone(),
                LType::from_name(&f.type_name, &struct_names, &enum_names)?,
            ));
        }
        struct_types.insert(s.name.clone(), fields);
    }

    let mut enum_types: EnumTable = HashMap::new();
    for e in &program.enums {
        let mut variants = Vec::new();
        for v in &e.variants {
            let mut fields = Vec::new();
            for f in &v.fields {
                fields.push((
                    f.name.clone(),
                    LType::from_name(&f.type_name, &struct_names, &enum_names)?,
                ));
            }
            variants.push((v.name.clone(), fields));
        }
        enum_types.insert(e.name.clone(), variants);
    }

    let mut fn_sigs: HashMap<String, FnSig> = HashMap::new();
    for f in &program.functions {
        let params = f
            .params
            .iter()
            .map(|p: &Param| LType::from_name(&p.type_name, &struct_names, &enum_names))
            .collect::<Result<Vec<_>, _>>()?;
        let ret = match &f.return_type {
            Some(t) => LType::from_name(t, &struct_names, &enum_names)?,
            None => LType::Void,
        };
        fn_sigs.insert(f.name.clone(), FnSig { params, ret });
    }

    let mut out = Vec::new();
    out.push("declare i32 @printf(i8*, ...)".to_string());
    out.push("declare i64 @strlen(i8*)".to_string());
    out.push("declare i8* @malloc(i64)".to_string());
    out.push("declare i8* @strcpy(i8*, i8*)".to_string());
    out.push("declare i8* @strcat(i8*, i8*)".to_string());
    out.push("declare i32 @strcmp(i8*, i8*)".to_string());
    out.push("declare i8* @memcpy(i8*, i8*, i64)".to_string());
    out.push("declare void @exit(i32)".to_string());
    out.push("declare void @kairo_fatal(i8*)".to_string());
    out.push("declare void @kairo_set_args(i32, i8**)".to_string());

    for s in &program.structs {
        let field_types: Vec<String> = struct_types[&s.name]
            .iter()
            .map(|(_, t)| t.llvm())
            .collect();
        out.push(format!(
            "%{} = type {{ {} }}",
            s.name,
            field_types.join(", ")
        ));
    }

    if !program.enums.is_empty() {
        out.push("%__kairo_enum = type { i32, i8* }".to_string());
        for e in &program.enums {
            for (variant_name, fields) in &enum_types[&e.name] {
                if fields.is_empty() {
                    continue;
                }
                let field_types: Vec<String> = fields.iter().map(|(_, t)| t.llvm()).collect();
                out.push(format!(
                    "%{}_{} = type {{ {} }}",
                    e.name,
                    variant_name,
                    field_types.join(", ")
                ));
            }
        }
    }

    out.push("%__kairo_array = type { i64, i8* }".to_string());

    out.push("declare i8* @kairo_int_to_string(i64)".to_string());
    out.push("declare i8* @kairo_bool_to_string(i32)".to_string());
    out.push("declare i8* @kairo_float_to_string(double)".to_string());
    for b in kairo_builtins::BUILTINS {
        out.push(builtin_declaration(b));
    }

    out.push(r#"@.int_fmt = private unnamed_addr constant [6 x i8] c"%lld\0A\00""#.to_string());
    out.push(r#"@.str_fmt = private unnamed_addr constant [4 x i8] c"%s\0A\00""#.to_string());
    out.push(r#"@.true_str = private unnamed_addr constant [6 x i8] c"true\0A\00""#.to_string());
    out.push(r#"@.false_str = private unnamed_addr constant [7 x i8] c"false\0A\00""#.to_string());
    let (oob_escaped, oob_len) = llvm_escape_string("index out of bounds");
    out.push(format!(
        "@.oob_msg = private unnamed_addr constant [{oob_len} x i8] c\"{oob_escaped}\""
    ));

    let (div_escaped, div_len) = llvm_escape_string(DIV_MSG);
    out.push(format!(
        "@.div_msg = private unnamed_addr constant [{div_len} x i8] c\"{div_escaped}\""
    ));

    let mut string_globals: HashMap<String, (String, usize)> = HashMap::new();
    for (i, s) in collect_string_literals(program).into_iter().enumerate() {
        let label = format!("@.str{}", i + 1);
        let (escaped, len) = llvm_escape_string(&s);
        out.push(format!(
            "{label} = private unnamed_addr constant [{len} x i8] c\"{escaped}\""
        ));
        string_globals.insert(s, (label, len));
    }
    out.push(String::new());

    for f in &program.functions {
        if f.name == "main" {
            continue;
        }
        let sig = fn_sigs.get(&f.name).expect("signature precomputed");
        let mut gen = FnCodegen::new(
            &fn_sigs,
            &string_globals,
            &struct_types,
            &enum_types,
            oob_len,
        );
        out.push(gen.generate_function(f, sig)?);
        out.push(String::new());
    }

    let kairo_main = program.functions.iter().find(|f| f.name == "main").unwrap();
    let main_sig = fn_sigs.get("main").expect("signature precomputed");
    let mut renamed = kairo_main.clone();
    renamed.name = "kairo_main".to_string();
    let mut gen = FnCodegen::new(
        &fn_sigs,
        &string_globals,
        &struct_types,
        &enum_types,
        oob_len,
    );
    out.push(gen.generate_function(&renamed, main_sig)?);
    out.push(String::new());

    out.push("define i32 @main(i32 %argc, i8** %argv) {".to_string());
    out.push("entry:".to_string());
    out.push("  call void @kairo_set_args(i32 %argc, i8** %argv)".to_string());
    out.push("  call void @kairo_main()".to_string());
    out.push("  ret i32 0".to_string());
    out.push("}".to_string());
    Ok(out.join("\n"))
}

fn llvm_escape_string(s: &str) -> (String, usize) {
    let mut out = String::new();
    let mut len = 0;
    for byte in s.bytes() {
        len += 1;
        match byte {
            b'\\' => out.push_str("\\5C"),
            b'"' => out.push_str("\\22"),
            0x20..=0x7E => out.push(byte as char),
            other => out.push_str(&format!("\\{other:02X}")),
        }
    }
    len += 1;
    out.push_str("\\00");
    (out, len)
}

fn collect_string_literals(program: &HProgram) -> Vec<String> {
    let mut found = Vec::new();
    for f in &program.functions {
        collect_in_stmts(&f.body, &mut found);
    }
    found
}

fn collect_in_stmts(stmts: &[HStmt], found: &mut Vec<String>) {
    for s in stmts {
        collect_in_stmt(s, found);
    }
}

fn collect_in_stmt(stmt: &HStmt, found: &mut Vec<String>) {
    match stmt {
        HStmt::VariableDecl { value, .. } => collect_in_expr(value, found),
        HStmt::Assign { value, .. } => collect_in_expr(value, found),
        HStmt::IndexAssign { index, value, .. } => {
            collect_in_expr(index, found);
            collect_in_expr(value, found);
        }
        HStmt::Expr(e) => collect_in_expr(e, found),
        HStmt::If {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_in_expr(condition, found);
            collect_in_stmts(then_branch, found);
            if let Some(b) = else_branch {
                collect_in_stmts(b, found);
            }
        }
        HStmt::While { condition, body } => {
            collect_in_expr(condition, found);
            collect_in_stmts(body, found);
        }
        HStmt::Return(expr) => {
            if let Some(e) = expr {
                collect_in_expr(e, found);
            }
        }
    }
}

fn collect_in_expr(expr: &HExpr, found: &mut Vec<String>) {
    match expr {
        HExpr::StringLiteral(s) => {
            if !found.contains(s) {
                found.push(s.clone());
            }
        }
        HExpr::IntLiteral(_)
        | HExpr::BoolLiteral(_)
        | HExpr::Identifier(_)
        | HExpr::FloatLiteral(_) => {}
        HExpr::Binary { left, right, .. } => {
            collect_in_expr(left, found);
            collect_in_expr(right, found);
        }
        HExpr::Call { args, .. } => {
            for a in args {
                collect_in_expr(a, found);
            }
        }
        HExpr::StructLiteral { fields, .. } | HExpr::EnumLiteral { fields, .. } => {
            for (_, e) in fields {
                collect_in_expr(e, found);
            }
        }
        HExpr::FieldAccess { object, .. } => collect_in_expr(object, found),
        HExpr::ArrayLiteral(elements) => {
            for e in elements {
                collect_in_expr(e, found);
            }
        }
        HExpr::Index { array, index } => {
            collect_in_expr(array, found);
            collect_in_expr(index, found);
        }
        HExpr::Try(inner) => collect_in_expr(inner, found),
        HExpr::IsVariant { scrutinee, .. } => collect_in_expr(scrutinee, found),
        HExpr::VariantField { scrutinee, .. } => collect_in_expr(scrutinee, found),
        HExpr::Unary { operand, .. } => collect_in_expr(operand, found),
    }
}

fn btype_to_ltype(b: BType) -> LType {
    match b {
        BType::Int => LType::Int,
        BType::Bool => LType::I1,
        BType::Float => LType::Float,
        BType::Str => LType::Str,
        BType::StrArray => LType::Array(Box::new(LType::Str)),
        BType::Unit => LType::Void,
    }
}

fn ltype_to_btype(t: &LType) -> Option<BType> {
    match t {
        LType::Int => Some(BType::Int),
        LType::Float => Some(BType::Float),
        LType::I1 => Some(BType::Bool),
        LType::Str => Some(BType::Str),
        LType::Array(inner) if **inner == LType::Str => Some(BType::StrArray),
        _ => None,
    }
}

/// The C runtime takes and returns Bool as `int`, so declarations use i32
/// there; gen_builtin_call converts at the boundary.
fn c_abi_type(b: BType) -> String {
    match b {
        BType::Bool => "i32".to_string(),
        other => btype_to_ltype(other).llvm(),
    }
}

fn builtin_declaration(b: &Builtin) -> String {
    let params: Vec<String> = b.params.iter().map(|p| c_abi_type(*p)).collect();
    format!(
        "declare {} @{}({})",
        c_abi_type(b.ret),
        b.c_symbol,
        params.join(", ")
    )
}

struct FnCodegen<'a> {
    fn_sigs: &'a HashMap<String, FnSig>,
    strings: &'a HashMap<String, (String, usize)>,
    struct_types: &'a StructTable,
    enum_types: &'a EnumTable,
    oob_len: usize,
    scopes: Vec<HashMap<String, (String, LType)>>,
    allocas: Vec<String>,
    slot_counter: usize,
    lines: Vec<String>,
    temp_counter: usize,
    block_counter: usize,
    terminated: bool,
}

impl<'a> FnCodegen<'a> {
    fn new(
        fn_sigs: &'a HashMap<String, FnSig>,
        strings: &'a HashMap<String, (String, usize)>,
        struct_types: &'a StructTable,
        enum_types: &'a EnumTable,
        oob_len: usize,
    ) -> Self {
        Self {
            fn_sigs,
            strings,
            struct_types,
            enum_types,
            oob_len,
            scopes: vec![HashMap::new()],
            allocas: Vec::new(),
            slot_counter: 0,
            lines: Vec::new(),
            temp_counter: 0,
            block_counter: 0,
            terminated: false,
        }
    }

    fn gen_builtin_call(
        &mut self,
        name: &str,
        args: &[HExpr],
    ) -> Result<(String, LType), CodegenError> {
        let mut vals = Vec::with_capacity(args.len());
        for arg in args {
            vals.push(self.gen_expr(arg)?);
        }

        let btypes: Option<Vec<BType>> = vals.iter().map(|(_, ty)| ltype_to_btype(ty)).collect();
        let b = btypes
            .and_then(|bt| kairo_builtins::resolve(name, &bt))
            .ok_or_else(|| {
                CodegenError::UnsupportedFeature(format!("no matching signature for `{name}`"))
            })?;

        let mut arg_strs = Vec::new();
        for ((val, ty), param) in vals.iter().zip(b.params) {
            if *param == BType::Bool {
                let wide = self.fresh_temp();
                self.emit(format!("  {wide} = zext i1 {val} to i32"));
                arg_strs.push(format!("i32 {wide}"));
            } else {
                arg_strs.push(format!("{} {val}", ty.llvm()));
            }
        }

        if b.ret == BType::Unit {
            self.emit(format!(
                "  call void @{}({})",
                b.c_symbol,
                arg_strs.join(", ")
            ));
            return Ok(("0".to_string(), LType::Void));
        }

        let ret_ty = btype_to_ltype(b.ret);
        let t = self.fresh_temp();
        if b.ret == BType::Bool {
            let raw = self.fresh_temp();
            self.emit(format!(
                "  {raw} = call i32 @{}({})",
                b.c_symbol,
                arg_strs.join(", ")
            ));
            self.emit(format!("  {t} = icmp ne i32 {raw}, 0"));
        } else {
            self.emit(format!(
                "  {t} = call {} @{}({})",
                ret_ty.llvm(),
                b.c_symbol,
                arg_strs.join(", ")
            ));
        }
        Ok((t, ret_ty))
    }

    fn gen_to_string(&mut self, args: &[HExpr]) -> Result<(String, LType), CodegenError> {
        if args.len() != 1 {
            return Err(CodegenError::UnsupportedFeature(
                "toString expects exactly 1 argument".to_string(),
            ));
        }
        let (val, ty) = self.gen_expr(&args[0])?;
        match ty {
            LType::Int => {
                let t = self.fresh_temp();
                self.emit(format!("  {t} = call i8* @kairo_int_to_string(i64 {val})"));
                Ok((t, LType::Str))
            }
            LType::I1 => {
                let wide = self.fresh_temp();
                self.emit(format!("  {wide} = zext i1 {val} to i32"));
                let t = self.fresh_temp();
                self.emit(format!(
                    "  {t} = call i8* @kairo_bool_to_string(i32 {wide})"
                ));
                Ok((t, LType::Str))
            }
            LType::Float => {
                let t = self.fresh_temp();
                self.emit(format!(
                    "  {t} = call i8* @kairo_float_to_string(double {val})"
                ));
                Ok((t, LType::Str))
            }
            LType::Str => Ok((val, LType::Str)),
            _ => Err(CodegenError::UnsupportedFeature(
                "toString supports Int, Bool and String".to_string(),
            )),
        }
    }

    fn fresh_temp(&mut self) -> String {
        self.temp_counter += 1;
        format!("%t{}", self.temp_counter)
    }

    fn fresh_idx(&mut self) -> usize {
        self.block_counter += 1;
        self.block_counter
    }

    fn emit(&mut self, line: impl Into<String>) {
        if !self.terminated {
            self.lines.push(line.into());
        }
    }

    fn start_block(&mut self, label: &str) {
        self.lines.push(format!("{label}:"));
        self.terminated = false;
    }

    fn emit_sizeof(&mut self, llvm_ty: &str) -> String {
        let size_ptr = self.fresh_temp();
        self.emit(format!(
            "  {size_ptr} = getelementptr {llvm_ty}, {llvm_ty}* null, i32 1"
        ));
        let size = self.fresh_temp();
        self.emit(format!("  {size} = ptrtoint {llvm_ty}* {size_ptr} to i64"));
        size
    }

    fn emit_bounds_check(&mut self, idx64: &str, len64: &str) {
        let inb = self.fresh_temp();
        self.emit(format!("  {inb} = icmp ult i64 {idx64}, {len64}"));
        let idx = self.fresh_idx();
        let ok_label = format!("idxok{idx}");
        let oob_label = format!("idxoob{idx}");
        self.emit(format!(
            "  br i1 {inb}, label %{ok_label}, label %{oob_label}"
        ));

        self.start_block(&oob_label);
        let msgp = self.fresh_temp();
        let len = self.oob_len;
        self.emit(format!(
            "  {msgp} = getelementptr [{len} x i8], [{len} x i8]* @.oob_msg, i32 0, i32 0"
        ));
        self.emit(format!("  call void @kairo_fatal(i8* {msgp})"));
        self.lines.push("  unreachable".to_string());
        self.terminated = true;

        self.start_block(&ok_label);
    }

    fn generate_function(
        &mut self,
        f: &HFunctionDecl,
        sig: &FnSig,
    ) -> Result<String, CodegenError> {
        if f.name == "kairo_main" && f.return_type.is_some() {
            return Err(CodegenError::UnsupportedFeature(
                "native codegen requires fn main() to have no return type".to_string(),
            ));
        }

        let ret_ty = sig.ret.clone();

        let mut param_decls = Vec::new();
        for (p, ty) in f.params.iter().zip(&sig.params) {
            param_decls.push(format!("{} %arg_{}", ty.llvm(), p.name));
        }

        self.terminated = false;
        for (p, ty) in f.params.iter().zip(&sig.params) {
            let slot = self.declare_local(&p.name, ty);
            self.lines.push(format!(
                "  store {} %arg_{}, {}* {slot}",
                ty.llvm(),
                p.name,
                ty.llvm()
            ));
        }

        self.gen_stmts(&f.body)?;

        if !self.terminated {
            match &ret_ty {
                LType::Void => self.lines.push("  ret void".to_string()),
                LType::Int => self.lines.push("  ret i64 0".to_string()),
                LType::Float => self.lines.push("  ret double 0.0".to_string()),
                LType::I1 => self.lines.push("  ret i1 0".to_string()),
                LType::Str => self.lines.push("  ret i8* null".to_string()),
                LType::Struct(name) => self.lines.push(format!("  ret %{name}* null")),
                LType::Enum(_) => self.lines.push("  ret %__kairo_enum* null".to_string()),
                LType::Array(_) => self.lines.push("  ret %__kairo_array* null".to_string()),
            }
        }

        let mut out = Vec::new();
        out.push(format!(
            "define {} @{}({}) {{",
            ret_ty.llvm(),
            f.name,
            param_decls.join(", ")
        ));
        out.push("entry:".to_string());
        out.extend(self.allocas.drain(..));
        out.extend(self.lines.drain(..));
        out.push("}".to_string());
        Ok(out.join("\n"))
    }

    fn gen_stmts(&mut self, stmts: &[HStmt]) -> Result<(), CodegenError> {
        for s in stmts {
            if self.terminated {
                break;
            }
            self.gen_stmt(s)?;
        }
        Ok(())
    }

    fn gen_stmt(&mut self, stmt: &HStmt) -> Result<(), CodegenError> {
        match stmt {
            HStmt::VariableDecl { name, value, .. } => {
                // Evaluate first, declare second, so an inner `x := x + 1`
                // reads the outer `x`.
                let (val, ty) = self.gen_expr(value)?;
                let slot = self.declare_local(name, &ty);
                self.emit(format!(
                    "  store {} {val}, {}* {slot}",
                    ty.llvm(),
                    ty.llvm()
                ));
                Ok(())
            }
            HStmt::Assign { name, value } => {
                let (val, ty) = self.gen_expr(value)?;
                let (slot, _) = self
                    .lookup(name)
                    .ok_or_else(|| CodegenError::UndefinedVariable(name.clone()))?;
                self.emit(format!(
                    "  store {} {val}, {}* {slot}",
                    ty.llvm(),
                    ty.llvm()
                ));
                Ok(())
            }
            HStmt::IndexAssign { name, index, value } => {
                let (slot, arr_ty) = self
                    .lookup(name)
                    .ok_or_else(|| CodegenError::UndefinedVariable(name.clone()))?;
                let LType::Array(elem_ty) = arr_ty else {
                    return Err(CodegenError::UnsupportedFeature(
                        "index assignment on a non-array value".to_string(),
                    ));
                };

                let arr_val = self.fresh_temp();
                self.emit(format!(
                    "  {arr_val} = load %__kairo_array*, %__kairo_array** {slot}"
                ));

                let (idx64, _) = self.gen_expr(index)?;

                let len_ptr = self.fresh_temp();
                self.emit(format!(
                    "  {len_ptr} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 0"
                ));
                let len64 = self.fresh_temp();
                self.emit(format!("  {len64} = load i64, i64* {len_ptr}"));

                self.emit_bounds_check(&idx64, &len64);

                let data_field = self.fresh_temp();
                self.emit(format!(
                    "  {data_field} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 1"
                ));
                let raw = self.fresh_temp();
                self.emit(format!("  {raw} = load i8*, i8** {data_field}"));
                let elem_llvm = elem_ty.llvm();
                let typed = self.fresh_temp();
                self.emit(format!("  {typed} = bitcast i8* {raw} to {elem_llvm}*"));
                let elem_ptr = self.fresh_temp();
                self.emit(format!(
                    "  {elem_ptr} = getelementptr {elem_llvm}, {elem_llvm}* {typed}, i64 {idx64}"
                ));

                let (val, _) = self.gen_expr(value)?;
                self.emit(format!(
                    "  store {elem_llvm} {val}, {elem_llvm}* {elem_ptr}"
                ));
                Ok(())
            }
            HStmt::Expr(e) => {
                self.gen_expr(e)?;
                Ok(())
            }
            HStmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let (cond_val, _) = self.gen_expr(condition)?;
                let idx = self.fresh_idx();
                let then_label = format!("then{idx}");
                let else_label = format!("else{idx}");
                let merge_label = format!("merge{idx}");

                self.emit(format!(
                    "  br i1 {cond_val}, label %{then_label}, label %{else_label}"
                ));

                self.start_block(&then_label);
                self.push_scope();
                self.gen_stmts(then_branch)?;
                self.pop_scope();
                let then_terminated = self.terminated;
                if !then_terminated {
                    self.emit(format!("  br label %{merge_label}"));
                }

                self.start_block(&else_label);
                if let Some(else_stmts) = else_branch {
                    self.push_scope();
                    self.gen_stmts(else_stmts)?;
                    self.pop_scope();
                }
                let else_terminated = self.terminated;
                if !else_terminated {
                    self.emit(format!("  br label %{merge_label}"));
                }

                if then_terminated && else_terminated {
                    self.start_block(&merge_label);
                    self.lines.push("  unreachable".to_string());
                    self.terminated = true;
                } else {
                    self.start_block(&merge_label);
                }
                Ok(())
            }
            HStmt::While { condition, body } => {
                let idx = self.fresh_idx();
                let cond_label = format!("whilecond{idx}");
                let body_label = format!("whilebody{idx}");
                let end_label = format!("whileend{idx}");

                self.emit(format!("  br label %{cond_label}"));
                self.start_block(&cond_label);
                let (cond_val, _) = self.gen_expr(condition)?;
                self.emit(format!(
                    "  br i1 {cond_val}, label %{body_label}, label %{end_label}"
                ));

                self.start_block(&body_label);
                self.push_scope();
                self.gen_stmts(body)?;
                self.pop_scope();
                if !self.terminated {
                    self.emit(format!("  br label %{cond_label}"));
                }

                self.start_block(&end_label);
                Ok(())
            }
            HStmt::Return(expr) => {
                match expr {
                    Some(e) => {
                        let (val, ty) = self.gen_expr(e)?;
                        self.lines.push(format!("  ret {} {val}", ty.llvm()));
                    }
                    None => self.lines.push("  ret void".to_string()),
                }
                self.terminated = true;
                Ok(())
            }
        }
    }

    fn gen_expr(&mut self, expr: &HExpr) -> Result<(String, LType), CodegenError> {
        match expr {
            HExpr::IntLiteral(v) => Ok((v.to_string(), LType::Int)),
            HExpr::FloatLiteral(x) => Ok((format!("0x{:016X}", x.to_bits()), LType::Float)),
            HExpr::BoolLiteral(b) => Ok((if *b { "1" } else { "0" }.to_string(), LType::I1)),
            HExpr::StringLiteral(s) => {
                let (label, len) = self
                    .strings
                    .get(s)
                    .cloned()
                    .expect("string literal precollected by collect_string_literals");
                let t = self.fresh_temp();
                self.emit(format!(
                    "  {t} = getelementptr [{len} x i8], [{len} x i8]* {label}, i32 0, i32 0"
                ));
                Ok((t, LType::Str))
            }
            HExpr::Identifier(name) => {
                let (slot, ty) = self
                    .lookup(name)
                    .ok_or_else(|| CodegenError::UndefinedVariable(name.clone()))?;
                let t = self.fresh_temp();
                self.emit(format!("  {t} = load {}, {}* {slot}", ty.llvm(), ty.llvm()));
                Ok((t, ty))
            }
            HExpr::Binary { left, op, right } => match op {
                BinaryOp::And | BinaryOp::Or => self.gen_logical(left, *op, right),
                _ => self.gen_binary(left, *op, right),
            },
            HExpr::Unary { op, operand } => self.gen_unary(*op, operand),
            HExpr::Call { callee, args } => self.gen_call(callee, args),
            HExpr::StructLiteral { name, fields } => self.gen_struct_literal(name, fields),
            HExpr::FieldAccess { object, field } => self.gen_field_access(object, field),
            HExpr::EnumLiteral {
                enum_name,
                variant,
                fields,
            } => self.gen_enum_literal(enum_name, variant, fields),
            HExpr::IsVariant {
                scrutinee,
                enum_name,
                variant,
            } => self.gen_is_variant(scrutinee, enum_name, variant),
            HExpr::VariantField {
                scrutinee,
                enum_name,
                variant,
                field,
            } => self.gen_variant_field(scrutinee, enum_name, variant, field),
            HExpr::ArrayLiteral(elements) => self.gen_array_literal(elements),
            HExpr::Index { array, index } => self.gen_index(array, index),
            HExpr::Try(inner) => self.gen_try(inner),
        }
    }

    /// `?`: evaluate inner (must be an enum value), branch on whether
    /// its tag is `Ok`. If not Ok, return the whole enum value
    /// unchanged from the current function immediately (no cast
    /// needed — every enum shares one physical LLVM type). If Ok,
    /// extract and continue with its `value` field.
    fn gen_try(&mut self, inner: &HExpr) -> Result<(String, LType), CodegenError> {
        let (obj, ty) = self.gen_expr(inner)?;
        let LType::Enum(enum_name) = ty else {
            return Err(CodegenError::UnsupportedFeature(
                "? requires an enum value".to_string(),
            ));
        };
        let (ok_tag, ok_fields) = self.find_variant(&enum_name, "Ok")?;
        self.find_variant(&enum_name, "Err")?; // just confirm it exists

        let value_idx = ok_fields
            .iter()
            .position(|(n, _)| n == "value")
            .ok_or_else(|| {
                CodegenError::UnsupportedFeature(format!(
                    "enum `{}` variant `Ok` has no `value` field",
                    enum_name
                ))
            })?;
        let value_ty = ok_fields[value_idx].1.clone();

        let tag_ptr = self.fresh_temp();
        self.emit(format!(
            "  {tag_ptr} = getelementptr %__kairo_enum, %__kairo_enum* {obj}, i32 0, i32 0"
        ));
        let loaded_tag = self.fresh_temp();
        self.emit(format!("  {loaded_tag} = load i32, i32* {tag_ptr}"));
        let is_ok = self.fresh_temp();
        self.emit(format!("  {is_ok} = icmp eq i32 {loaded_tag}, {ok_tag}"));

        let idx = self.fresh_idx();
        let ok_label = format!("tryok{idx}");
        let err_label = format!("tryerr{idx}");
        self.emit(format!(
            "  br i1 {is_ok}, label %{ok_label}, label %{err_label}"
        ));

        self.start_block(&err_label);
        self.lines.push(format!("  ret %__kairo_enum* {obj}"));
        self.terminated = true;

        self.start_block(&ok_label);
        let payload_type = format!("%{enum_name}_Ok");
        let payload_ptr_field = self.fresh_temp();
        self.emit(format!(
            "  {payload_ptr_field} = getelementptr %__kairo_enum, %__kairo_enum* {obj}, i32 0, i32 1"
        ));
        let payload_raw = self.fresh_temp();
        self.emit(format!(
            "  {payload_raw} = load i8*, i8** {payload_ptr_field}"
        ));
        let payload_obj = self.fresh_temp();
        self.emit(format!(
            "  {payload_obj} = bitcast i8* {payload_raw} to {payload_type}*"
        ));
        let fptr = self.fresh_temp();
        self.emit(format!(
            "  {fptr} = getelementptr {payload_type}, {payload_type}* {payload_obj}, i32 0, i32 {value_idx}"
        ));
        let t = self.fresh_temp();
        self.emit(format!(
            "  {t} = load {}, {}* {fptr}",
            value_ty.llvm(),
            value_ty.llvm()
        ));
        Ok((t, value_ty))
    }

    fn gen_array_literal(&mut self, elements: &[HExpr]) -> Result<(String, LType), CodegenError> {
        if elements.is_empty() {
            return Err(CodegenError::UnsupportedFeature(
                "empty array literals are not yet supported in native codegen".to_string(),
            ));
        }

        let mut values = Vec::with_capacity(elements.len());
        let mut elem_ty: Option<LType> = None;
        for e in elements {
            let (val, ty) = self.gen_expr(e)?;
            elem_ty.get_or_insert_with(|| ty.clone());
            values.push(val);
        }
        let elem_ty = elem_ty.unwrap();
        let elem_llvm = elem_ty.llvm();
        let count = values.len() as i64;

        let elemsize = self.emit_sizeof(&elem_llvm);
        let total_bytes = self.fresh_temp();
        self.emit(format!("  {total_bytes} = mul i64 {count}, {elemsize}"));
        let buf_raw = self.fresh_temp();
        self.emit(format!("  {buf_raw} = call i8* @malloc(i64 {total_bytes})"));
        let buf_typed = self.fresh_temp();
        self.emit(format!(
            "  {buf_typed} = bitcast i8* {buf_raw} to {elem_llvm}*"
        ));

        for (i, val) in values.iter().enumerate() {
            let elem_ptr = self.fresh_temp();
            self.emit(format!(
                "  {elem_ptr} = getelementptr {elem_llvm}, {elem_llvm}* {buf_typed}, i64 {i}"
            ));
            self.emit(format!(
                "  store {elem_llvm} {val}, {elem_llvm}* {elem_ptr}"
            ));
        }

        let arr_size = self.emit_sizeof("%__kairo_array");
        let arr_raw = self.fresh_temp();
        self.emit(format!("  {arr_raw} = call i8* @malloc(i64 {arr_size})"));
        let arr_obj = self.fresh_temp();
        self.emit(format!(
            "  {arr_obj} = bitcast i8* {arr_raw} to %__kairo_array*"
        ));

        let len_ptr = self.fresh_temp();
        self.emit(format!(
            "  {len_ptr} = getelementptr %__kairo_array, %__kairo_array* {arr_obj}, i32 0, i32 0"
        ));
        self.emit(format!("  store i64 {count}, i64* {len_ptr}"));
        let data_ptr = self.fresh_temp();
        self.emit(format!(
            "  {data_ptr} = getelementptr %__kairo_array, %__kairo_array* {arr_obj}, i32 0, i32 1"
        ));
        self.emit(format!("  store i8* {buf_raw}, i8** {data_ptr}"));

        Ok((arr_obj, LType::Array(Box::new(elem_ty))))
    }

    fn gen_index(&mut self, array: &HExpr, index: &HExpr) -> Result<(String, LType), CodegenError> {
        let (arr_val, arr_ty) = self.gen_expr(array)?;
        let LType::Array(elem_ty) = arr_ty else {
            return Err(CodegenError::UnsupportedFeature(
                "indexing a non-array value".to_string(),
            ));
        };

        let (idx64, _) = self.gen_expr(index)?;

        let len_ptr = self.fresh_temp();
        self.emit(format!(
            "  {len_ptr} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 0"
        ));
        let len64 = self.fresh_temp();
        self.emit(format!("  {len64} = load i64, i64* {len_ptr}"));

        self.emit_bounds_check(&idx64, &len64);

        let data_field = self.fresh_temp();
        self.emit(format!(
            "  {data_field} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 1"
        ));
        let raw = self.fresh_temp();
        self.emit(format!("  {raw} = load i8*, i8** {data_field}"));
        let elem_llvm = elem_ty.llvm();
        let typed = self.fresh_temp();
        self.emit(format!("  {typed} = bitcast i8* {raw} to {elem_llvm}*"));
        let elem_ptr = self.fresh_temp();
        self.emit(format!(
            "  {elem_ptr} = getelementptr {elem_llvm}, {elem_llvm}* {typed}, i64 {idx64}"
        ));
        let t = self.fresh_temp();
        self.emit(format!("  {t} = load {elem_llvm}, {elem_llvm}* {elem_ptr}"));
        Ok((t, *elem_ty))
    }

    fn gen_struct_literal(
        &mut self,
        name: &str,
        fields: &[(String, HExpr)],
    ) -> Result<(String, LType), CodegenError> {
        let field_table = self.struct_types.get(name).cloned().ok_or_else(|| {
            CodegenError::UnsupportedFeature(format!(
                "undefined struct `{}` in native codegen",
                name
            ))
        })?;

        let size_ptr = self.fresh_temp();
        self.emit(format!(
            "  {size_ptr} = getelementptr %{name}, %{name}* null, i32 1"
        ));
        let size = self.fresh_temp();
        self.emit(format!("  {size} = ptrtoint %{name}* {size_ptr} to i64"));
        let raw = self.fresh_temp();
        self.emit(format!("  {raw} = call i8* @malloc(i64 {size})"));
        let obj = self.fresh_temp();
        self.emit(format!("  {obj} = bitcast i8* {raw} to %{name}*"));

        for (field_name, field_expr) in fields {
            let (val, _) = self.gen_expr(field_expr)?;
            let idx = field_table
                .iter()
                .position(|(n, _)| n == field_name)
                .ok_or_else(|| {
                    CodegenError::UnsupportedFeature(format!(
                        "struct `{}` has no field `{}`",
                        name, field_name
                    ))
                })?;
            let field_ty = &field_table[idx].1;
            let field_ptr = self.fresh_temp();
            self.emit(format!(
                "  {field_ptr} = getelementptr %{name}, %{name}* {obj}, i32 0, i32 {idx}"
            ));
            self.emit(format!(
                "  store {} {val}, {}* {field_ptr}",
                field_ty.llvm(),
                field_ty.llvm()
            ));
        }

        Ok((obj, LType::Struct(name.to_string())))
    }

    fn gen_field_access(
        &mut self,
        object: &HExpr,
        field: &str,
    ) -> Result<(String, LType), CodegenError> {
        let (obj_val, obj_ty) = self.gen_expr(object)?;
        let LType::Struct(struct_name) = obj_ty else {
            return Err(CodegenError::UnsupportedFeature(
                "field access on a non-struct value is not supported in native codegen".to_string(),
            ));
        };
        let field_table = self
            .struct_types
            .get(&struct_name)
            .cloned()
            .ok_or_else(|| {
                CodegenError::UnsupportedFeature(format!(
                    "undefined struct `{}` in native codegen",
                    struct_name
                ))
            })?;
        let idx = field_table
            .iter()
            .position(|(n, _)| n == field)
            .ok_or_else(|| {
                CodegenError::UnsupportedFeature(format!(
                    "struct `{}` has no field `{}`",
                    struct_name, field
                ))
            })?;
        let field_ty = field_table[idx].1.clone();

        let field_ptr = self.fresh_temp();
        self.emit(format!(
            "  {field_ptr} = getelementptr %{struct_name}, %{struct_name}* {obj_val}, i32 0, i32 {idx}"
        ));
        let t = self.fresh_temp();
        self.emit(format!(
            "  {t} = load {}, {}* {field_ptr}",
            field_ty.llvm(),
            field_ty.llvm()
        ));
        Ok((t, field_ty))
    }

    fn find_variant(
        &self,
        enum_name: &str,
        variant: &str,
    ) -> Result<(usize, Vec<(String, LType)>), CodegenError> {
        let variants = self.enum_types.get(enum_name).ok_or_else(|| {
            CodegenError::UnsupportedFeature(format!(
                "undefined enum `{}` in native codegen",
                enum_name
            ))
        })?;
        variants
            .iter()
            .position(|(n, _)| n == variant)
            .map(|idx| (idx, variants[idx].1.clone()))
            .ok_or_else(|| {
                CodegenError::UnsupportedFeature(format!(
                    "enum `{}` has no variant `{}`",
                    enum_name, variant
                ))
            })
    }

    fn gen_enum_literal(
        &mut self,
        enum_name: &str,
        variant: &str,
        fields: &[(String, HExpr)],
    ) -> Result<(String, LType), CodegenError> {
        let (tag, field_table) = self.find_variant(enum_name, variant)?;

        let union_size_ptr = self.fresh_temp();
        self.emit(format!(
            "  {union_size_ptr} = getelementptr %__kairo_enum, %__kairo_enum* null, i32 1"
        ));
        let union_size = self.fresh_temp();
        self.emit(format!(
            "  {union_size} = ptrtoint %__kairo_enum* {union_size_ptr} to i64"
        ));
        let union_raw = self.fresh_temp();
        self.emit(format!(
            "  {union_raw} = call i8* @malloc(i64 {union_size})"
        ));
        let union_obj = self.fresh_temp();
        self.emit(format!(
            "  {union_obj} = bitcast i8* {union_raw} to %__kairo_enum*"
        ));

        let tag_ptr = self.fresh_temp();
        self.emit(format!(
            "  {tag_ptr} = getelementptr %__kairo_enum, %__kairo_enum* {union_obj}, i32 0, i32 0"
        ));
        self.emit(format!("  store i32 {tag}, i32* {tag_ptr}"));

        let payload_ptr_field = self.fresh_temp();
        self.emit(format!(
            "  {payload_ptr_field} = getelementptr %__kairo_enum, %__kairo_enum* {union_obj}, i32 0, i32 1"
        ));

        if field_table.is_empty() {
            self.emit(format!("  store i8* null, i8** {payload_ptr_field}"));
        } else {
            let payload_type = format!("%{enum_name}_{variant}");
            let psize_ptr = self.fresh_temp();
            self.emit(format!(
                "  {psize_ptr} = getelementptr {payload_type}, {payload_type}* null, i32 1"
            ));
            let psize = self.fresh_temp();
            self.emit(format!(
                "  {psize} = ptrtoint {payload_type}* {psize_ptr} to i64"
            ));
            let praw = self.fresh_temp();
            self.emit(format!("  {praw} = call i8* @malloc(i64 {psize})"));
            let payload_obj = self.fresh_temp();
            self.emit(format!(
                "  {payload_obj} = bitcast i8* {praw} to {payload_type}*"
            ));

            for (field_name, field_expr) in fields {
                let (val, _) = self.gen_expr(field_expr)?;
                let idx = field_table
                    .iter()
                    .position(|(n, _)| n == field_name)
                    .ok_or_else(|| {
                        CodegenError::UnsupportedFeature(format!(
                            "variant `{}::{}` has no field `{}`",
                            enum_name, variant, field_name
                        ))
                    })?;
                let field_ty = &field_table[idx].1;
                let fptr = self.fresh_temp();
                self.emit(format!(
                    "  {fptr} = getelementptr {payload_type}, {payload_type}* {payload_obj}, i32 0, i32 {idx}"
                ));
                self.emit(format!(
                    "  store {} {val}, {}* {fptr}",
                    field_ty.llvm(),
                    field_ty.llvm()
                ));
            }

            self.emit(format!("  store i8* {praw}, i8** {payload_ptr_field}"));
        }

        Ok((union_obj, LType::Enum(enum_name.to_string())))
    }

    fn gen_is_variant(
        &mut self,
        scrutinee: &HExpr,
        enum_name: &str,
        variant: &str,
    ) -> Result<(String, LType), CodegenError> {
        let (tag, _) = self.find_variant(enum_name, variant)?;
        let (obj, _) = self.gen_expr(scrutinee)?;

        let tag_ptr = self.fresh_temp();
        self.emit(format!(
            "  {tag_ptr} = getelementptr %__kairo_enum, %__kairo_enum* {obj}, i32 0, i32 0"
        ));
        let loaded_tag = self.fresh_temp();
        self.emit(format!("  {loaded_tag} = load i32, i32* {tag_ptr}"));
        let t = self.fresh_temp();
        self.emit(format!("  {t} = icmp eq i32 {loaded_tag}, {tag}"));
        Ok((t, LType::I1))
    }

    fn gen_variant_field(
        &mut self,
        scrutinee: &HExpr,
        enum_name: &str,
        variant: &str,
        field: &str,
    ) -> Result<(String, LType), CodegenError> {
        let (_, field_table) = self.find_variant(enum_name, variant)?;
        let idx = field_table
            .iter()
            .position(|(n, _)| n == field)
            .ok_or_else(|| {
                CodegenError::UnsupportedFeature(format!(
                    "variant `{}::{}` has no field `{}`",
                    enum_name, variant, field
                ))
            })?;
        let field_ty = field_table[idx].1.clone();
        let payload_type = format!("%{enum_name}_{variant}");

        let (obj, _) = self.gen_expr(scrutinee)?;
        let payload_ptr_field = self.fresh_temp();
        self.emit(format!(
            "  {payload_ptr_field} = getelementptr %__kairo_enum, %__kairo_enum* {obj}, i32 0, i32 1"
        ));
        let payload_raw = self.fresh_temp();
        self.emit(format!(
            "  {payload_raw} = load i8*, i8** {payload_ptr_field}"
        ));
        let payload_obj = self.fresh_temp();
        self.emit(format!(
            "  {payload_obj} = bitcast i8* {payload_raw} to {payload_type}*"
        ));

        let fptr = self.fresh_temp();
        self.emit(format!(
            "  {fptr} = getelementptr {payload_type}, {payload_type}* {payload_obj}, i32 0, i32 {idx}"
        ));
        let t = self.fresh_temp();
        self.emit(format!(
            "  {t} = load {}, {}* {fptr}",
            field_ty.llvm(),
            field_ty.llvm()
        ));
        Ok((t, field_ty))
    }

    fn gen_binary(
        &mut self,
        left: &HExpr,
        op: BinaryOp,
        right: &HExpr,
    ) -> Result<(String, LType), CodegenError> {
        let (l, lty) = self.gen_expr(left)?;
        let (r, _) = self.gen_expr(right)?;

        use BinaryOp::*;
        match op {
            _ if lty == LType::Float => {
                let t = self.fresh_temp();
                let (instr, ty) = match op {
                    Add => (format!("fadd double {l}, {r}"), LType::Float),
                    Sub => (format!("fsub double {l}, {r}"), LType::Float),
                    Mul => (format!("fmul double {l}, {r}"), LType::Float),
                    Div => (format!("fdiv double {l}, {r}"), LType::Float),
                    Lt => (format!("fcmp olt double {l}, {r}"), LType::I1),
                    Gt => (format!("fcmp ogt double {l}, {r}"), LType::I1),
                    Le => (format!("fcmp ole double {l}, {r}"), LType::I1),
                    Ge => (format!("fcmp oge double {l}, {r}"), LType::I1),
                    Eq => (format!("fcmp oeq double {l}, {r}"), LType::I1),
                    NotEq => (format!("fcmp une double {l}, {r}"), LType::I1),
                    Rem | And | Or => unreachable!("rejected by the type checker"),
                };
                self.emit(format!("  {t} = {instr}"));
                Ok((t, ty))
            }
            Eq | NotEq if matches!(lty, LType::Struct(_) | LType::Enum(_) | LType::Array(_)) => {
                Err(CodegenError::UnsupportedFeature(
                    "struct/enum/array equality is not yet supported in native codegen".to_string(),
                ))
            }
            Add if lty == LType::Str => {
                let len_a = self.fresh_temp();
                self.emit(format!("  {len_a} = call i64 @strlen(i8* {l})"));
                let len_b = self.fresh_temp();
                self.emit(format!("  {len_b} = call i64 @strlen(i8* {r})"));
                let total = self.fresh_temp();
                self.emit(format!("  {total} = add i64 {len_a}, {len_b}"));
                let total1 = self.fresh_temp();
                self.emit(format!("  {total1} = add i64 {total}, 1"));
                let buf = self.fresh_temp();
                self.emit(format!("  {buf} = call i8* @malloc(i64 {total1})"));
                let copy_res = self.fresh_temp();
                self.emit(format!(
                    "  {copy_res} = call i8* @strcpy(i8* {buf}, i8* {l})"
                ));
                let cat_res = self.fresh_temp();
                self.emit(format!(
                    "  {cat_res} = call i8* @strcat(i8* {buf}, i8* {r})"
                ));
                Ok((buf, LType::Str))
            }
            Eq if lty == LType::Str => {
                let cmp = self.fresh_temp();
                self.emit(format!("  {cmp} = call i32 @strcmp(i8* {l}, i8* {r})"));
                let t = self.fresh_temp();
                self.emit(format!("  {t} = icmp eq i32 {cmp}, 0"));
                Ok((t, LType::I1))
            }
            NotEq if lty == LType::Str => {
                let cmp = self.fresh_temp();
                self.emit(format!("  {cmp} = call i32 @strcmp(i8* {l}, i8* {r})"));
                let t = self.fresh_temp();
                self.emit(format!("  {t} = icmp ne i32 {cmp}, 0"));
                Ok((t, LType::I1))
            }
            Div | Rem => {
                // Print a message and exit(1) on a zero divisor, matching
                // the interpreter's clean DivisionByZero error instead of
                // LLVM's undefined behavior for sdiv.
                let is_zero = self.fresh_temp();
                self.emit(format!("  {is_zero} = icmp eq i64 {r}, 0"));
                let idx = self.fresh_idx();
                let ok_label = format!("divok{idx}");
                let zero_label = format!("divzero{idx}");
                self.emit(format!(
                    "  br i1 {is_zero}, label %{zero_label}, label %{ok_label}"
                ));

                self.start_block(&zero_label);
                let len = llvm_escape_string(DIV_MSG).1;
                let msgp = self.fresh_temp();
                self.emit(format!(
                    "  {msgp} = getelementptr [{len} x i8], [{len} x i8]* @.div_msg, i32 0, i32 0"
                ));
                self.emit(format!("  call void @kairo_fatal(i8* {msgp})"));
                self.lines.push("  unreachable".to_string());
                self.terminated = true;

                self.start_block(&ok_label);
                let t = self.fresh_temp();
                let instr = if op == Div { "sdiv" } else { "srem" };
                self.emit(format!("  {t} = {instr} i64 {l}, {r}"));
                Ok((t, LType::Int))
            }
            _ => {
                let t = self.fresh_temp();
                let (instr, result_ty) = match op {
                    Add => (format!("add i64 {l}, {r}"), LType::Int),
                    Sub => (format!("sub i64 {l}, {r}"), LType::Int),
                    Mul => (format!("mul i64 {l}, {r}"), LType::Int),
                    Div | Rem | And | Or => unreachable!("handled by dedicated arms above"),
                    Lt => (format!("icmp slt i64 {l}, {r}"), LType::I1),
                    Gt => (format!("icmp sgt i64 {l}, {r}"), LType::I1),
                    Le => (format!("icmp sle i64 {l}, {r}"), LType::I1),
                    Ge => (format!("icmp sge i64 {l}, {r}"), LType::I1),
                    Eq => {
                        let ty = if lty == LType::I1 { "i1" } else { "i64" };
                        (format!("icmp eq {ty} {l}, {r}"), LType::I1)
                    }
                    NotEq => {
                        let ty = if lty == LType::I1 { "i1" } else { "i64" };
                        (format!("icmp ne {ty} {l}, {r}"), LType::I1)
                    }
                };
                self.emit(format!("  {t} = {instr}"));
                Ok((t, result_ty))
            }
        }
    }

    fn gen_call(&mut self, callee: &str, args: &[HExpr]) -> Result<(String, LType), CodegenError> {
        if callee == "print" {
            if args.len() != 1 {
                return Err(CodegenError::UnsupportedFeature(
                    "print expects exactly 1 argument".to_string(),
                ));
            }
            let (val, ty) = self.gen_expr(&args[0])?;
            match ty {
                LType::Int => {
                    let fmt_ptr = self.fresh_temp();
                    self.emit(format!(
                        "  {fmt_ptr} = getelementptr [6 x i8], [6 x i8]* @.int_fmt, i32 0, i32 0"
                    ));
                    let t = self.fresh_temp();
                    self.emit(format!(
                        "  {t} = call i32 (i8*, ...) @printf(i8* {fmt_ptr}, i64 {val})"
                    ));
                }
                LType::I1 => {
                    let idx = self.fresh_idx();
                    let true_label = format!("printtrue{idx}");
                    let false_label = format!("printfalse{idx}");
                    let end_label = format!("printend{idx}");
                    self.emit(format!(
                        "  br i1 {val}, label %{true_label}, label %{false_label}"
                    ));

                    self.start_block(&true_label);
                    let tp = self.fresh_temp();
                    self.emit(format!(
                        "  {tp} = getelementptr [6 x i8], [6 x i8]* @.true_str, i32 0, i32 0"
                    ));
                    self.emit(format!("  call i32 (i8*, ...) @printf(i8* {tp})"));
                    self.emit(format!("  br label %{end_label}"));

                    self.start_block(&false_label);
                    let fp = self.fresh_temp();
                    self.emit(format!(
                        "  {fp} = getelementptr [7 x i8], [7 x i8]* @.false_str, i32 0, i32 0"
                    ));
                    self.emit(format!("  call i32 (i8*, ...) @printf(i8* {fp})"));
                    self.emit(format!("  br label %{end_label}"));

                    self.start_block(&end_label);
                }
                LType::Str => {
                    let fmt_ptr = self.fresh_temp();
                    self.emit(format!(
                        "  {fmt_ptr} = getelementptr [4 x i8], [4 x i8]* @.str_fmt, i32 0, i32 0"
                    ));
                    let t = self.fresh_temp();
                    self.emit(format!(
                        "  {t} = call i32 (i8*, ...) @printf(i8* {fmt_ptr}, i8* {val})"
                    ));
                }
                LType::Float => {
                    let s = self.fresh_temp();
                    self.emit(format!(
                        "  {s} = call i8* @kairo_float_to_string(double {val})"
                    ));
                    let fmt_ptr = self.fresh_temp();
                    self.emit(format!(
                        "  {fmt_ptr} = getelementptr [4 x i8], [4 x i8]* @.str_fmt, i32 0, i32 0"
                    ));
                    let t = self.fresh_temp();
                    self.emit(format!(
                        "  {t} = call i32 (i8*, ...) @printf(i8* {fmt_ptr}, i8* {s})"
                    ));
                }
                LType::Struct(_) | LType::Enum(_) | LType::Array(_) => {
                    return Err(CodegenError::UnsupportedFeature(
                        "print of struct/enum/array values is not yet supported in native codegen"
                            .to_string(),
                    ));
                }
                LType::Void => unreachable!("print argument cannot be void"),
            }
            return Ok(("0".to_string(), LType::Void));
        }

        if callee == "len" {
            if args.len() != 1 {
                return Err(CodegenError::UnsupportedFeature(
                    "len expects exactly 1 argument".to_string(),
                ));
            }
            let (arr_val, arr_ty) = self.gen_expr(&args[0])?;
            if arr_ty == LType::Str {
                let n = self.fresh_temp();
                self.emit(format!("  {n} = call i64 @strlen(i8* {arr_val})"));
                return Ok((n, LType::Int));
            }
            if !matches!(arr_ty, LType::Array(_)) {
                return Err(CodegenError::UnsupportedFeature(
                    "len expects an array".to_string(),
                ));
            }
            let len_ptr = self.fresh_temp();
            self.emit(format!(
                "  {len_ptr} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 0"
            ));
            let len64 = self.fresh_temp();
            self.emit(format!("  {len64} = load i64, i64* {len_ptr}"));
            return Ok((len64, LType::Int));
        }

        if callee == "push" {
            if args.len() != 2 {
                return Err(CodegenError::UnsupportedFeature(
                    "push expects exactly 2 arguments".to_string(),
                ));
            }
            let (arr_val, arr_ty) = self.gen_expr(&args[0])?;
            let LType::Array(elem_ty) = arr_ty else {
                return Err(CodegenError::UnsupportedFeature(
                    "push expects an array as its first argument".to_string(),
                ));
            };
            let (item_val, _) = self.gen_expr(&args[1])?;
            let elem_llvm = elem_ty.llvm();

            let len_ptr = self.fresh_temp();
            self.emit(format!(
                "  {len_ptr} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 0"
            ));
            let old_len = self.fresh_temp();
            self.emit(format!("  {old_len} = load i64, i64* {len_ptr}"));
            let data_ptr_field = self.fresh_temp();
            self.emit(format!(
                "  {data_ptr_field} = getelementptr %__kairo_array, %__kairo_array* {arr_val}, i32 0, i32 1"
            ));
            let old_raw = self.fresh_temp();
            self.emit(format!("  {old_raw} = load i8*, i8** {data_ptr_field}"));

            let elemsize = self.emit_sizeof(&elem_llvm);
            let old_bytes = self.fresh_temp();
            self.emit(format!("  {old_bytes} = mul i64 {old_len}, {elemsize}"));
            let new_len = self.fresh_temp();
            self.emit(format!("  {new_len} = add i64 {old_len}, 1"));
            let new_bytes = self.fresh_temp();
            self.emit(format!("  {new_bytes} = mul i64 {new_len}, {elemsize}"));

            let new_raw = self.fresh_temp();
            self.emit(format!("  {new_raw} = call i8* @malloc(i64 {new_bytes})"));
            let memcpy_res = self.fresh_temp();
            self.emit(format!(
                "  {memcpy_res} = call i8* @memcpy(i8* {new_raw}, i8* {old_raw}, i64 {old_bytes})"
            ));

            let new_typed = self.fresh_temp();
            self.emit(format!(
                "  {new_typed} = bitcast i8* {new_raw} to {elem_llvm}*"
            ));
            let new_elem_ptr = self.fresh_temp();
            self.emit(format!(
                "  {new_elem_ptr} = getelementptr {elem_llvm}, {elem_llvm}* {new_typed}, i64 {old_len}"
            ));
            self.emit(format!(
                "  store {elem_llvm} {item_val}, {elem_llvm}* {new_elem_ptr}"
            ));

            let new_arr_size = self.emit_sizeof("%__kairo_array");
            let new_arr_raw = self.fresh_temp();
            self.emit(format!(
                "  {new_arr_raw} = call i8* @malloc(i64 {new_arr_size})"
            ));
            let new_arr_obj = self.fresh_temp();
            self.emit(format!(
                "  {new_arr_obj} = bitcast i8* {new_arr_raw} to %__kairo_array*"
            ));
            let new_len_ptr = self.fresh_temp();
            self.emit(format!(
                "  {new_len_ptr} = getelementptr %__kairo_array, %__kairo_array* {new_arr_obj}, i32 0, i32 0"
            ));
            self.emit(format!("  store i64 {new_len}, i64* {new_len_ptr}"));
            let new_data_ptr = self.fresh_temp();
            self.emit(format!(
                "  {new_data_ptr} = getelementptr %__kairo_array, %__kairo_array* {new_arr_obj}, i32 0, i32 1"
            ));
            self.emit(format!("  store i8* {new_raw}, i8** {new_data_ptr}"));

            return Ok((new_arr_obj, LType::Array(elem_ty)));
        }

        if !self.fn_sigs.contains_key(callee) {
            if callee == "toString" {
                return self.gen_to_string(args);
            }
            if kairo_builtins::is_builtin(callee) {
                return self.gen_builtin_call(callee, args);
            }
        }

        let sig = self
            .fn_sigs
            .get(callee)
            .ok_or_else(|| CodegenError::UndefinedFunction(callee.to_string()))?;
        let ret_ty = sig.ret.clone();

        let mut arg_strs = Vec::new();
        for a in args {
            let (val, ty) = self.gen_expr(a)?;
            arg_strs.push(format!("{} {val}", ty.llvm()));
        }

        let call_expr = format!(
            "call {} @{}({})",
            ret_ty.llvm(),
            callee,
            arg_strs.join(", ")
        );
        if ret_ty == LType::Void {
            self.emit(format!("  {call_expr}"));
            Ok(("0".to_string(), LType::Void))
        } else {
            let t = self.fresh_temp();
            self.emit(format!("  {t} = {call_expr}"));
            Ok((t, ret_ty))
        }
    }

    fn lookup(&self, name: &str) -> Option<(String, LType)> {
        self.scopes.iter().rev().find_map(|s| s.get(name)).cloned()
    }

    /// Reserves a uniquely named stack slot. The alloca is hoisted to the
    /// function's entry block (see generate_function), so slots declared in
    /// loops don't grow the stack per iteration, and the same name in
    /// different blocks never collides.
    fn declare_local(&mut self, name: &str, ty: &LType) -> String {
        self.slot_counter += 1;
        let slot = format!("%{}.{}", name, self.slot_counter);
        self.allocas
            .push(format!("  {slot} = alloca {}", ty.llvm()));
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), (slot.clone(), ty.clone()));
        }
        slot
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// A stack slot with no source-level name, hoisted like declare_local.
    fn temp_slot(&mut self, ty: &LType) -> String {
        self.slot_counter += 1;
        let slot = format!("%tmp.{}", self.slot_counter);
        self.allocas
            .push(format!("  {slot} = alloca {}", ty.llvm()));
        slot
    }

    fn gen_unary(&mut self, op: UnaryOp, operand: &HExpr) -> Result<(String, LType), CodegenError> {
        let (v, ty) = self.gen_expr(operand)?;
        let t = self.fresh_temp();
        match op {
            UnaryOp::Neg if ty == LType::Float => {
                self.emit(format!("  {t} = fneg double {v}"));
                Ok((t, LType::Float))
            }
            UnaryOp::Neg => {
                self.emit(format!("  {t} = sub i64 0, {v}"));
                Ok((t, LType::Int))
            }
            UnaryOp::Not => {
                self.emit(format!("  {t} = xor i1 {v}, true"));
                Ok((t, LType::I1))
            }
        }
    }

    /// Short-circuiting `&&` / `||`: the right operand is evaluated in its
    /// own block, so it only runs when the left one doesn't decide the result.
    fn gen_logical(
        &mut self,
        left: &HExpr,
        op: BinaryOp,
        right: &HExpr,
    ) -> Result<(String, LType), CodegenError> {
        let (l, _) = self.gen_expr(left)?;
        let slot = self.temp_slot(&LType::I1);
        self.emit(format!("  store i1 {l}, i1* {slot}"));

        let idx = self.fresh_idx();
        let rhs_label = format!("logrhs{idx}");
        let end_label = format!("logend{idx}");
        if op == BinaryOp::And {
            self.emit(format!(
                "  br i1 {l}, label %{rhs_label}, label %{end_label}"
            ));
        } else {
            self.emit(format!(
                "  br i1 {l}, label %{end_label}, label %{rhs_label}"
            ));
        }

        self.start_block(&rhs_label);
        let (r, _) = self.gen_expr(right)?;
        self.emit(format!("  store i1 {r}, i1* {slot}"));
        self.emit(format!("  br label %{end_label}"));

        self.start_block(&end_label);
        let t = self.fresh_temp();
        self.emit(format!("  {t} = load i1, i1* {slot}"));
        Ok((t, LType::I1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_hir::lower_program;
    use kairo_lexer::Lexer;
    use kairo_parser::Parser;

    fn gen_source(source: &str) -> Result<String, CodegenError> {
        let tokens = Lexer::new(source).tokenize().expect("lex failed");
        let ast = Parser::new(tokens).parse_program().expect("parse failed");
        let hir = lower_program(&ast);
        generate(&hir)
    }

    #[test]
    fn generates_int_arithmetic_and_print() {
        let ir = gen_source("fn main() { x := 2 + 3 * 4\nprint(x) }").unwrap();
        assert!(ir.contains("define void @kairo_main()"));
        assert!(ir.contains("mul i64"));
        assert!(ir.contains("call i32 (i8*, ...) @printf"));
    }

    #[test]
    fn generates_recursive_function_call() {
        let source = r#"
            fn fib(n: Int) -> Int {
                if n < 2 { return n }
                return fib(n - 1) + fib(n - 2)
            }
            fn main() { print(fib(10)) }
        "#;
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("call i64 @fib("));
    }

    #[test]
    fn rejects_missing_main() {
        let err = gen_source("fn notMain() {}").unwrap_err();
        assert_eq!(err, CodegenError::NoMainFunction);
    }

    #[test]
    fn generates_struct_construction_and_field_access() {
        let source = r#"
            struct Point { x: Int, y: Int }
            fn main() {
                p := Point { x: 3, y: 4 }
                print(p.x)
            }
        "#;
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("%Point = type { i64, i64 }"));
    }

    #[test]
    fn generates_enum_construction_and_match() {
        let source = r#"
            enum Status { Pending, Failed(reason: String) }
            fn main() {
                s := Status::Failed(reason: "timeout")
                match s {
                    Status::Pending => { print("pending") }
                    Status::Failed(reason) => { print(reason) }
                }
            }
        "#;
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("%__kairo_enum = type { i32, i8* }"));
    }

    #[test]
    fn generates_array_literal_and_index() {
        let source = "fn main() { a := [1, 2, 3]\nprint(a[1]) }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("%__kairo_array = type { i64, i8* }"));
        assert!(ir.contains("@.oob_msg"));
    }

    #[test]
    fn generates_push_builtin() {
        let source = "fn main() { a := [1, 2]\nb := push(a, 3)\nprint(len(b)) }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("call i8* @memcpy"));
    }

    #[test]
    fn generates_try_operator_branches() {
        let source = r#"
            enum IntResult { Ok(value: Int), Err(error: String) }
            fn make() -> IntResult { return IntResult::Ok(value: 5) }
            fn compute() -> IntResult {
                x := make()?
                return IntResult::Ok(value: x + 1)
            }
            fn main() {}
        "#;
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("tryok1:"));
        assert!(ir.contains("tryerr1:"));
        assert!(ir.contains("ret %__kairo_enum*"));
        assert!(ir.contains("%IntResult_Ok = type { i64 }"));
    }

    #[test]
    fn rejects_try_on_non_enum() {
        let source = "fn f() -> Int { x := 5?\nreturn x }\nfn main() {}";
        let err = gen_source(source).unwrap_err();
        assert!(matches!(err, CodegenError::UnsupportedFeature(_)));
    }

    #[test]
    fn generates_division_by_zero_check() {
        let ir = gen_source("fn main() { print(10 / 2) }").unwrap();
        assert!(ir.contains("icmp eq i64"));
        assert!(ir.contains("divzero1:"));
        assert!(ir.contains("@.div_msg"));
        assert!(ir.contains("sdiv i64"));
    }

    #[test]
    fn uses_64_bit_int_print_format() {
        let ir = gen_source("fn main() { print(1) }").unwrap();
        assert!(ir.contains(r#"c"%lld\0A\00""#));
    }

    #[test]
    fn hoists_allocas_out_of_loops() {
        let source = r#"
            fn main() {
                mut i := 0
                while i < 3 {
                    y := i * 2
                    print(y)
                    i = i + 1
                }
            }
        "#;
        let ir = gen_source(source).unwrap();
        let entry = ir.find("entry:").unwrap();
        let loop_start = ir.find("whilecond1:").unwrap();
        let alloca_y = ir.find("%y.").unwrap();
        assert!(alloca_y > entry && alloca_y < loop_start);
    }

    #[test]
    fn same_name_in_different_blocks_gets_distinct_slots() {
        let source = r#"
            fn main() {
                x := 1
                if true {
                    x := 2
                    print(x)
                }
                print(x)
            }
        "#;
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("%x.1 = alloca"));
        assert!(ir.contains("%x.2 = alloca"));
    }

    #[test]
    fn generates_remainder_with_zero_check() {
        let ir = gen_source("fn main() { print(7 % 3) }").unwrap();
        assert!(ir.contains("srem i64"));
        assert!(ir.contains("divzero1:"));
    }

    #[test]
    fn generates_unary_operators() {
        let ir = gen_source("fn main() { print(-5)\nprint(!true) }").unwrap();
        assert!(ir.contains("sub i64 0,"));
        assert!(ir.contains("xor i1"));
    }

    #[test]
    fn generates_short_circuit_logic() {
        let ir = gen_source("fn main() { print(true && false) }").unwrap();
        assert!(ir.contains("logrhs1:"));
        assert!(ir.contains("logend1:"));
    }

    #[test]
    fn generates_for_loop_as_while() {
        let ir = gen_source("fn main() { for i in 0..3 { print(i) } }").unwrap();
        assert!(ir.contains("whilecond1:"));
        assert!(ir.contains("%__for_i_"));
    }

    #[test]
    fn escapes_newlines_in_string_constants() {
        let ir = gen_source(r#"fn main() { print("a\nb") }"#).unwrap();
        assert!(ir.contains(r"a\0Ab"));
    }

    #[test]
    fn generates_stdlib_calls() {
        let source =
            "fn main() { n := toInt(\"7\")\nprint(isInt(\"x\"))\nprint(toString(n) + \"!\") }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("call i64 @kairo_to_int"));
        assert!(ir.contains("call i32 @kairo_is_int"));
        assert!(ir.contains("icmp ne i32"));
        assert!(ir.contains("call i8* @kairo_int_to_string"));
    }

    #[test]
    fn generates_string_len() {
        let ir = gen_source("fn main() { print(len(\"abc\")) }").unwrap();
        assert!(ir.contains("call i64 @strlen"));
    }

    #[test]
    fn generates_input_call() {
        let ir = gen_source("fn main() { print(input()) }").unwrap();
        assert!(ir.contains("call i8* @kairo_input()"));
    }

    #[test]
    fn generates_string_function_calls() {
        let source = "fn main() { parts := split(\"a,b\", \",\")\nprint(join(parts, \"-\"))\nprint(substring(\"abc\", 0, 1)) }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("declare %__kairo_array* @kairo_split(i8*, i8*)"));
        assert!(ir.contains("call %__kairo_array* @kairo_split(i8*"));
        assert!(ir.contains("call i8* @kairo_join(%__kairo_array*"));
        assert!(ir.contains("call i8* @kairo_substring(i8*"));
    }

    #[test]
    fn generates_file_args_and_exit_calls() {
        let source = "fn main() { writeFile(\"a\", \"b\")\nprint(readFile(\"a\"))\nprint(fileExists(\"a\"))\nprint(len(args()))\nexit(1) }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("call void @kairo_write_file(i8*"));
        assert!(ir.contains("call i8* @kairo_read_file(i8*"));
        assert!(ir.contains("call %__kairo_array* @kairo_args()"));
        assert!(ir.contains("call void @kairo_exit(i64"));
        assert!(ir.contains("define i32 @main(i32 %argc, i8** %argv)"));
    }

    #[test]
    fn runtime_errors_call_kairo_fatal() {
        let ir = gen_source("fn main() { print(10 / 2) }").unwrap();
        assert!(ir.contains("call void @kairo_fatal(i8*"));
        assert!(!ir.contains("call void @exit(i32 1)"));
    }

    #[test]
    fn generates_float_arithmetic() {
        let ir = gen_source("fn main() { x := 1.5 * 2.0 + 0.25\nprint(x < 4.0) }").unwrap();
        assert!(ir.contains("fmul double"));
        assert!(ir.contains("fadd double"));
        assert!(ir.contains("fcmp olt double"));
        assert!(ir.contains("0x3FF8000000000000"));
    }

    #[test]
    fn generates_float_printing_and_conversions() {
        let source =
            "fn main() { x := toFloat(3)\nprint(x)\nprint(toInt(x))\nprint(toFloat(\"2.5\")) }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("call double @kairo_int_to_float(i64"));
        assert!(ir.contains("call i64 @kairo_float_to_int(double"));
        assert!(ir.contains("call double @kairo_to_float(i8*"));
        assert!(ir.contains("call i8* @kairo_float_to_string(double"));
    }

    #[test]
    fn float_division_has_no_zero_check() {
        let ir = gen_source("fn main() { print(1.0 / 0.0) }").unwrap();
        assert!(ir.contains("fdiv double"));
        assert!(!ir.contains("divzero"));
    }

    #[test]
    fn generates_math_calls() {
        let source = "fn main() { print(sqrt(2.0))\nprint(abs(-3))\nprint(abs(-1.5))\nprint(max(1, 2))\nprint(max(1.0, 2.0))\nprint(pi()) }";
        let ir = gen_source(source).unwrap();
        assert!(ir.contains("call double @kairo_sqrt(double"));
        assert!(ir.contains("call i64 @kairo_abs_int(i64"));
        assert!(ir.contains("call double @kairo_abs_float(double"));
        assert!(ir.contains("call i64 @kairo_max_int(i64"));
        assert!(ir.contains("call double @kairo_max_float(double"));
        assert!(ir.contains("call double @kairo_pi()"));
    }
}
