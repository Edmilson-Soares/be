//! Bodies of the `__be_*` functions requested by the lowering: checked arithmetic,
//! `float` operations, conversions and globals. They are internal and marked `alwaysinline`.

use super::llvm::{be, LlvmBackend};
use crate::ir;
use inkwell::attributes::{Attribute, AttributeLoc};
use inkwell::intrinsics::Intrinsic;
use inkwell::module::Linkage;
use inkwell::types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum};
use inkwell::values::{BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, IntValue, PointerValue};
use inkwell::{FloatPredicate, IntPredicate};

impl<'ctx> LlvmBackend<'ctx> {
    pub(super) fn define_helper(&self, f: &ir::Func, fv: FunctionValue<'ctx>) -> Result<(), String> {
        let ctx = self.context;
        let b = &self.builder;
        fv.set_linkage(Linkage::Internal);
        let attr = ctx.create_enum_attribute(Attribute::get_named_enum_kind_id("alwaysinline"), 0);
        fv.add_attribute(AttributeLoc::Function, attr);
        b.position_at_end(ctx.append_basic_block(fv, "entry"));
        let arg = |i| fv.get_nth_param(i).expect("helper parameter");
        let int = |i| arg(i).into_int_value();
        let flt = |i| arg(i).into_float_value();
        let i64t = ctx.i64_type();
        let ret = |v: &dyn BasicValue<'ctx>| b.build_return(Some(v)).map(|_| ()).map_err(be);

        if let Some(n) = f.name.strip_prefix("__be_gload.") {
            let g = self.global(n, f.ret);
            let v = b.build_load(self.basic_ty(f.ret), g, "g").map_err(be)?;
            return ret(&v);
        }
        if let Some(n) = f.name.strip_prefix("__be_gstore.") {
            let g = self.global(n, f.params[0]);
            b.build_store(g, arg(0)).map_err(be)?;
            b.build_return(None).map_err(be)?;
            return Ok(());
        }
        if let Some(code) = f.name.strip_prefix("__be_peek.") {
            let addr = self.address(int(0))?;
            let (t, signed) = self.c_type(code);
            let v = b.build_load(t, addr, "v").map_err(be)?;
            return ret(&self.widen(v, code, signed)?);
        }
        if let Some(code) = f.name.strip_prefix("__be_poke.") {
            let addr = self.address(int(0))?;
            let v = self.narrow(arg(1), code)?;
            b.build_store(addr, v).map_err(be)?;
            b.build_return(None).map_err(be)?;
            return Ok(());
        }
        if let Some(size) = f.name.strip_prefix("__be_offset.") {
            // `p`: a pointer of C, with 4 bytes in a system of 32 bits
            let size = match size {
                "p" => i64t.const_int(u64::from(self.word_bits / 8), false),
                n => i64t.const_int(n.parse().map_err(|_| "bad offset".to_string())?, false),
            };
            let bytes = b.build_int_mul(int(1), size, "bytes").map_err(be)?;
            return ret(&b.build_int_add(int(0), bytes, "addr").map_err(be)?);
        }
        if let Some(target) = f.name.strip_prefix("__be_fnaddr.") {
            // the address of a function (a task's entry point)
            let target = self.module.get_function(&super::llvm::symbol(target)).ok_or("unknown task entry")?;
            let pointer = target.as_global_value().as_pointer_value();
            return ret(&b.build_ptr_to_int(pointer, i64t, "fn").map_err(be)?);
        }
        if let Some(spec) = f.name.strip_prefix("__be_ffi.") {
            return self.define_ffi(spec, fv);
        }
        if f.name.starts_with("__be_range.") {
            let (v, lo, hi) = (int(0), int(1), int(2));
            let below = b.build_int_compare(IntPredicate::SLT, v, lo, "lo").map_err(be)?;
            let above = b.build_int_compare(IntPredicate::SGT, v, hi, "hi").map_err(be)?;
            self.guard(fv, b.build_or(below, above, "out").map_err(be)?, 1)?;
            return ret(&v);
        }
        if let Some(kind) = f.name.strip_prefix("__be_wrap.") {
            let (signed, bits) = kind.split_at(1);
            let small = match bits {
                "8" => ctx.i8_type(),
                "16" => ctx.i16_type(),
                _ => ctx.i32_type(),
            };
            let cut = b.build_int_truncate(int(0), small, "cut").map_err(be)?;
            let wide = if signed == "i" {
                b.build_int_s_extend(cut, i64t, "w")
            } else {
                b.build_int_z_extend(cut, i64t, "w")
            };
            return ret(&wide.map_err(be)?);
        }
        match &f.name["__be_".len()..] {
            op @ ("add" | "sub" | "mul") => {
                let v = self.checked(fv, &format!("s{op}"), int(0), int(1))?;
                ret(&v)
            }
            "neg" => {
                let v = self.checked(fv, "ssub", i64t.const_zero(), int(0))?;
                ret(&v)
            }
            op @ ("div" | "rem") => {
                let (x, y) = (int(0), int(1));
                let cmp = |a, c, name| b.build_int_compare(IntPredicate::EQ, a, c, name).map_err(be);
                self.guard(fv, cmp(y, i64t.const_zero(), "zero")?, 0)?;
                let m1 = cmp(y, i64t.const_all_ones(), "m1")?;
                if op == "div" {
                    let min = cmp(x, i64t.const_int(1u64 << 63, false), "min")?;
                    self.guard(fv, b.build_and(m1, min, "ovf").map_err(be)?, 1)?;
                    ret(&b.build_int_signed_div(x, y, "div").map_err(be)?)
                } else {
                    // x % -1 is 0 (also for the smallest integer, where `srem` would be undefined)
                    let safe = b
                        .build_select(m1, i64t.const_int(1, false), y, "d")
                        .map_err(be)?
                        .into_int_value();
                    ret(&b.build_int_signed_rem(x, safe, "rem").map_err(be)?)
                }
            }
            op @ ("uadd" | "usub" | "umul") => {
                let v = self.checked(fv, op, int(0), int(1))?;
                ret(&v)
            }
            op @ ("udiv" | "urem") => {
                let (x, y) = (int(0), int(1));
                let zero = b.build_int_compare(IntPredicate::EQ, y, i64t.const_zero(), "zero").map_err(be)?;
                self.guard(fv, zero, 0)?;
                if op == "udiv" {
                    ret(&b.build_int_unsigned_div(x, y, "div").map_err(be)?)
                } else {
                    ret(&b.build_int_unsigned_rem(x, y, "rem").map_err(be)?)
                }
            }
            op @ ("ult" | "ule") => {
                let p = if op == "ult" { IntPredicate::ULT } else { IntPredicate::ULE };
                ret(&b.build_int_compare(p, int(0), int(1), "c").map_err(be)?)
            }
            "p2i" => ret(&b.build_ptr_to_int(arg(0).into_pointer_value(), i64t, "p").map_err(be)?),
            "u2f" => ret(&b.build_unsigned_int_to_float(int(0), ctx.f64_type(), "f").map_err(be)?),
            "fround" => {
                let small = b.build_float_trunc(flt(0), ctx.f32_type(), "s").map_err(be)?;
                ret(&b.build_float_ext(small, ctx.f64_type(), "d").map_err(be)?)
            }
            "fconst" => ret(&b.build_bit_cast(int(0), ctx.f64_type(), "f").map_err(be)?),
            "fadd" => ret(&b.build_float_add(flt(0), flt(1), "f").map_err(be)?),
            "fsub" => ret(&b.build_float_sub(flt(0), flt(1), "f").map_err(be)?),
            "fmul" => ret(&b.build_float_mul(flt(0), flt(1), "f").map_err(be)?),
            "fdiv" => ret(&b.build_float_div(flt(0), flt(1), "f").map_err(be)?),
            "fneg" => ret(&b.build_float_neg(flt(0), "f").map_err(be)?),
            op @ ("feq" | "fne" | "flt" | "fle") => {
                let p = match op {
                    "feq" => FloatPredicate::OEQ,
                    "fne" => FloatPredicate::UNE,
                    "flt" => FloatPredicate::OLT,
                    _ => FloatPredicate::OLE,
                };
                ret(&b.build_float_compare(p, flt(0), flt(1), "c").map_err(be)?)
            }
            "i2f" => ret(&b.build_signed_int_to_float(int(0), ctx.f64_type(), "f").map_err(be)?),
            "b2i" => ret(&b.build_int_z_extend(int(0), i64t, "z").map_err(be)?),
            other => Err(format!("unknown helper __be_{other}")),
        }
    }

    /// In-memory (and C ABI) type of a code, and whether it is signed.
    fn c_type(&self, code: &str) -> (BasicTypeEnum<'ctx>, bool) {
        let ctx = self.context;
        let signed = code.starts_with('i');
        let t = match code {
            "b" => ctx.bool_type().into(),
            "i8" | "u8" => ctx.i8_type().into(),
            "i16" | "u16" => ctx.i16_type().into(),
            "i32" | "u32" => ctx.i32_type().into(),
            "usize" | "isize" => self.word().into(),
            "f32" => ctx.f32_type().into(),
            "f64" => ctx.f64_type().into(),
            "p" | "s" => ctx.ptr_type(Default::default()).into(),
            _ => ctx.i64_type().into(),
        };
        (t, signed)
    }

    /// `size_t`.
    fn word(&self) -> inkwell::types::IntType<'ctx> {
        self.context.custom_width_int_type(std::num::NonZeroU32::new(self.word_bits).expect("a pointer has bits")).expect("32 or 64")
    }

    fn address(&self, v: IntValue<'ctx>) -> Result<PointerValue<'ctx>, String> {
        let t = self.context.ptr_type(Default::default());
        self.builder.build_int_to_ptr(v, t, "addr").map_err(be)
    }

    /// In-memory value -> IR value (i64, f64, i1 or text pointer).
    fn widen(&self, v: BasicValueEnum<'ctx>, code: &str, signed: bool) -> Result<BasicValueEnum<'ctx>, String> {
        let b = &self.builder;
        let i64t = self.context.i64_type();
        Ok(match code {
            "isize" => b.build_int_s_extend_or_bit_cast(v.into_int_value(), i64t, "w").map_err(be)?.into(),
            "usize" => b.build_int_z_extend_or_bit_cast(v.into_int_value(), i64t, "w").map_err(be)?.into(),
            "i8" | "i16" | "i32" if signed => b.build_int_s_extend(v.into_int_value(), i64t, "w").map_err(be)?.into(),
            "u8" | "u16" | "u32" => b.build_int_z_extend(v.into_int_value(), i64t, "w").map_err(be)?.into(),
            "f32" => b.build_float_ext(v.into_float_value(), self.context.f64_type(), "w").map_err(be)?.into(),
            "p" => b.build_ptr_to_int(v.into_pointer_value(), i64t, "w").map_err(be)?.into(),
            _ => v,
        })
    }

    /// IR value -> in-memory value.
    fn narrow(&self, v: BasicValueEnum<'ctx>, code: &str) -> Result<BasicValueEnum<'ctx>, String> {
        let b = &self.builder;
        Ok(match code {
            "i8" | "i16" | "i32" | "u8" | "u16" | "u32" => {
                let t = self.c_type(code).0.into_int_type();
                b.build_int_truncate(v.into_int_value(), t, "n").map_err(be)?.into()
            }
            "usize" | "isize" => b.build_int_truncate_or_bit_cast(v.into_int_value(), self.word(), "n").map_err(be)?.into(),
            "f32" => b.build_float_trunc(v.into_float_value(), self.context.f32_type(), "n").map_err(be)?.into(),
            "p" => self.address(v.into_int_value())?.into(),
            _ => v,
        })
    }

    /// `name.return.param...`: calls the C function with its own types.
    fn define_ffi(&self, spec: &str, fv: FunctionValue<'ctx>) -> Result<(), String> {
        let b = &self.builder;
        let mut parts = spec.split('.');
        let name = parts.next().ok_or("bad ffi helper")?;
        let ret = parts.next().ok_or("bad ffi helper")?;
        let codes: Vec<&str> = parts.collect();
        let params: Vec<BasicMetadataTypeEnum> = codes.iter().map(|c| self.c_type(c).0.into()).collect();
        let ty = match ret {
            "v" => self.context.void_type().fn_type(&params, false),
            r => self.c_type(r).0.fn_type(&params, false),
        };
        let target = match self.module.get_function(name) {
            Some(f) if f.get_type() == ty => f,
            Some(_) => return Err(format!("'{name}' is already used by the runtime with another signature")),
            None => {
                let f = self.module.add_function(name, ty, None);
                // the C ABI requires sign or zero extension for the small types
                for (i, c) in codes.iter().enumerate() {
                    let ext = match *c {
                        "i8" | "i16" => "signext",
                        "u8" | "u16" | "b" => "zeroext",
                        _ => continue,
                    };
                    let a = self.context.create_enum_attribute(Attribute::get_named_enum_kind_id(ext), 0);
                    f.add_attribute(AttributeLoc::Param(i as u32), a);
                }
                f
            }
        };
        let mut args: Vec<BasicMetadataValueEnum> = Vec::new();
        for (i, c) in codes.iter().enumerate() {
            let v = fv.get_nth_param(i as u32).ok_or("missing ffi parameter")?;
            args.push(self.narrow(v, c)?.into());
        }
        let call = b.build_call(target, &args, "c").map_err(be)?;
        if ret == "v" {
            b.build_return(None).map_err(be)?;
        } else {
            let v = call.try_as_basic_value().unwrap_basic();
            let v = self.widen(v, ret, ret.starts_with('i'))?;
            b.build_return(Some(&v)).map_err(be)?;
        }
        Ok(())
    }

    fn global(&self, n: &str, ty: crate::types::Ty) -> inkwell::values::PointerValue<'ctx> {
        let name = format!(".bex.global.{n}");
        let g = self.module.get_global(&name).unwrap_or_else(|| {
            let t = self.basic_ty(ty);
            let g = self.module.add_global(t, None, &name);
            g.set_linkage(Linkage::Internal);
            g.set_initializer(&t.const_zero());
            g
        });
        g.as_pointer_value()
    }

    /// If `bad`, calls `be_panic(code)`; continues in a new block.
    fn guard(&self, fv: FunctionValue<'ctx>, bad: IntValue<'ctx>, code: u64) -> Result<(), String> {
        let ctx = self.context;
        let b = &self.builder;
        let panic = self.module.get_function("be_panic").unwrap_or_else(|| {
            let t = ctx.void_type().fn_type(&[ctx.i64_type().into()], false);
            self.module.add_function("be_panic", t, None)
        });
        let fail = ctx.append_basic_block(fv, "fail");
        let ok = ctx.append_basic_block(fv, "ok");
        b.build_conditional_branch(bad, fail, ok).map_err(be)?;
        b.position_at_end(fail);
        b.build_call(panic, &[ctx.i64_type().const_int(code, false).into()], "").map_err(be)?;
        b.build_unreachable().map_err(be)?;
        b.position_at_end(ok);
        Ok(())
    }

    fn checked(
        &self,
        fv: FunctionValue<'ctx>,
        op: &str,
        x: IntValue<'ctx>,
        y: IntValue<'ctx>,
    ) -> Result<BasicValueEnum<'ctx>, String> {
        let i64t = self.context.i64_type();
        let name = format!("llvm.{op}.with.overflow");
        let decl = Intrinsic::find(&name)
            .and_then(|i| i.get_declaration(&self.module, &[i64t.into()]))
            .ok_or_else(|| format!("missing intrinsic {name}"))?;
        let pair = self
            .builder
            .build_call(decl, &[x.into(), y.into()], "ovf")
            .map_err(be)?
            .try_as_basic_value()
            .unwrap_basic()
            .into_struct_value();
        let value = self.builder.build_extract_value(pair, 0, "v").map_err(be)?;
        let flag = self.builder.build_extract_value(pair, 1, "f").map_err(be)?.into_int_value();
        self.guard(fv, flag, 1)?;
        Ok(value)
    }
}
