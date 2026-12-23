// SPDX-License-Identifier: MIT
// DXIL → Metal 着色语言。分三层：
//   1. 位流（Bits）：LLVM 位码的基本读法——按位从低到高读、变长整数、块、缩写（「LLVM Bitcode File Format」）；
//   2. 模块（Module）：类型表、全局值和函数、常量、元数据、函数体里的指令，值按 LLVM 的编号规则排好；
//   3. 写 Metal（Writer）：认出 dx.op 的调用（DXIL 说明里的操作码表）和普通指令，一条条写成 Metal 着色语言。
// 现在只会直线代码（一个基本块）、读输入写输出、四则运算和类型转换；别的都记进 missing，不出错误的代码。
#include "dxil.h"

#include <algorithm>
#include <array>
#include <cstdio>
#include <cstring>
#include <deque>
#include <map>
#include <set>
#include <unordered_set>

namespace kdxil {
namespace {

const unsigned NONE = ~0u;

// ---- 1. 位流 ----

struct Op {
    bool literal = false;
    uint64_t value = 0;
    int encoding = 0; // 1 定长 2 变长 3 数组 4 六位字符 5 字节块
};
using Abbrev = std::vector<Op>;

struct Bits {
    const uint8_t *data = nullptr;
    size_t bytes = 0, at = 0; // at 以位计
    bool fail = false;

    uint64_t read(unsigned width)
    {
        uint64_t value = 0;
        for (unsigned i = 0; i < width; i++) {
            if (at / 8 >= bytes) {
                fail = true;
                return 0;
            }
            value |= (uint64_t)((data[at / 8] >> (at % 8)) & 1) << i;
            at++;
        }
        return value;
    }
    uint64_t vbr(unsigned width)
    {
        uint64_t value = 0;
        unsigned shift = 0;
        for (;;) {
            uint64_t piece = read(width);
            value |= (piece & ((1ull << (width - 1)) - 1)) << shift;
            if (!(piece & (1ull << (width - 1))) || fail) return value;
            shift += width - 1;
            if (shift > 63) {
                fail = true;
                return value;
            }
        }
    }
    void align32() { at = (at + 31) & ~(size_t)31; }
};

// 有符号的变长整数：最低位是符号（常量、PHI 的操作数这样存）
int64_t decode_signed(uint64_t v) { return (v & 1) ? -(int64_t)(v >> 1) : (int64_t)(v >> 1); }

// ---- 2. 模块 ----

enum class TypeKind { Void, Half, Float, Double, Int, Pointer, Array, Vector, Struct, Function, Label, Metadata, Other };
struct Type {
    TypeKind kind = TypeKind::Other;
    unsigned bits = 0;           // 整数的位数
    uint64_t count = 0;          // 数组、向量的元素数
    std::vector<unsigned> elems; // 数组、向量：[元素]；结构：各成员；函数：[返回, 参数…]
    bool vararg = false;
};

struct Constant {
    enum Kind { Undef, Null, Int, Float, Aggregate, Data, Gep, Cast, Other } kind = Other;
    uint64_t bits = 0; // 整数的值（已去掉符号编码）、浮点的位
    std::vector<uint64_t> elems;
};

struct Value {
    enum Kind { Global, Function, Constant, Argument, Instruction } kind;
    unsigned type;
    unsigned index; // 在各自表里的位置
};

struct Function {
    unsigned type = NONE; // 函数类型
    bool proto = true;    // 只有声明
    std::string name;
    unsigned value = NONE;
};

// 解开以后的一条指令；值都换成了绝对编号
struct Inst {
    unsigned code = 0;     // 位码里的指令号（FUNC_CODE_INST_*）
    unsigned type = NONE;  // 结果的类型；没结果是 NONE
    unsigned value = NONE; // 结果的值编号
    unsigned callee = NONE;
    unsigned opcode = 0;   // 四则运算、类型转换、比较的子号
    std::vector<unsigned> args;
    std::vector<uint64_t> extra; // 别的整数（下标、对齐……）
    bool exact = false; // 程序标了 precise：四则运算、比较没带 fast 标志，调用带 dx.precise（公开的 DXIL.rst「Precise」），不许换次序、不许合并、不许当 NaN 不存在
};

struct Metadata {
    enum Kind { String, Value, Node, Other } kind = Other;
    std::string text;
    unsigned value = NONE;
    std::vector<unsigned> ops; // 节点的操作数（元数据编号，NONE 是空）
};

// 全局变量：值的类型（不是指针）、地址空间（0 普通、3 组内共享）、初值的值编号
struct Global {
    unsigned type = NONE, space = 0, init = NONE;
    bool constant = false;
};

struct Module {
    std::vector<Type> types;
    std::vector<Global> globals;
    std::vector<Constant> constants;
    std::vector<Value> values;
    std::vector<Function> functions;
    std::vector<Metadata> metadata;
    std::map<std::string, std::vector<unsigned>> named; // 有名字的元数据 → 节点
    std::vector<Inst> body;                              // 唯一一个有函数体的函数的指令（DXIL 一个入口一个函数）
    unsigned body_function = NONE;
    unsigned blocks = 0;
    std::string error;

    bool fail(const std::string &why)
    {
        if (error.empty()) error = why;
        return false;
    }
    unsigned type_of(unsigned value) const { return value < values.size() ? values[value].type : NONE; }
    const Type *type(unsigned id) const { return id < types.size() ? &types[id] : nullptr; }
    // 找或者补一个类型（比较的结果 i1、alloca 的指针这类类型表里可能没有）
    unsigned find_type(const Type &want)
    {
        for (unsigned i = 0; i < types.size(); i++) {
            const Type &t = types[i];
            if (t.kind == want.kind && t.bits == want.bits && t.count == want.count && t.elems == want.elems) return i;
        }
        types.push_back(want);
        return (unsigned)types.size() - 1;
    }
    const Constant *constant(unsigned value) const
    {
        if (value >= values.size() || values[value].kind != Value::Constant) return nullptr;
        return &constants[values[value].index];
    }
};

struct Reader {
    Bits bits;
    Module &m;
    std::map<unsigned, std::vector<Abbrev>> info; // BLOCKINFO 给各种块定的缩写
    unsigned precise_kind = NONE;                 // 元数据种类表里 dx.precise 是第几种
    unsigned function_cursor = 0;                 // 下一个有函数体的函数
    std::vector<unsigned> with_body;

    explicit Reader(Module &module) : m(module) {}

    uint64_t scalar(const Op &op)
    {
        if (op.literal) return op.value;
        switch (op.encoding) {
        case 1: return bits.read((unsigned)op.value);
        case 2: return bits.vbr((unsigned)op.value);
        case 4: {
            uint64_t c = bits.read(6);
            return c < 26 ? 'a' + c : c < 52 ? 'A' + c - 26 : c < 62 ? '0' + c - 52 : c == 62 ? '.' : '_';
        }
        }
        bits.fail = true;
        return 0;
    }
    void record(const Abbrev *abbrev, unsigned &code, std::vector<uint64_t> &ops)
    {
        ops.clear();
        if (!abbrev) {
            code = (unsigned)bits.vbr(6);
            uint64_t n = bits.vbr(6);
            for (uint64_t i = 0; i < n && !bits.fail; i++) ops.push_back(bits.vbr(6));
            return;
        }
        std::vector<uint64_t> all;
        for (size_t i = 0; i < abbrev->size() && !bits.fail; i++) {
            const Op &op = (*abbrev)[i];
            if (!op.literal && op.encoding == 3) {
                uint64_t n = bits.vbr(6);
                if (i + 1 >= abbrev->size()) {
                    bits.fail = true;
                    break;
                }
                const Op &element = (*abbrev)[++i];
                for (uint64_t k = 0; k < n && !bits.fail; k++) all.push_back(scalar(element));
            } else if (!op.literal && op.encoding == 5) {
                uint64_t n = bits.vbr(6);
                bits.align32();
                for (uint64_t k = 0; k < n && !bits.fail; k++) all.push_back(bits.read(8));
                bits.align32();
            } else {
                all.push_back(scalar(op));
            }
        }
        code = all.empty() ? 0 : (unsigned)all[0];
        if (!all.empty()) ops.assign(all.begin() + 1, all.end());
    }
    Abbrev define_abbrev()
    {
        Abbrev abbrev;
        uint64_t n = bits.vbr(5);
        for (uint64_t i = 0; i < n && !bits.fail; i++) {
            Op op;
            op.literal = bits.read(1);
            if (op.literal) op.value = bits.vbr(8);
            else {
                op.encoding = (int)bits.read(3);
                if (op.encoding == 1 || op.encoding == 2) op.value = bits.vbr(5);
            }
            abbrev.push_back(op);
        }
        return abbrev;
    }

    static std::string chars(const std::vector<uint64_t> &ops, size_t from = 0)
    {
        std::string s;
        for (size_t i = from; i < ops.size(); i++) s += (char)ops[i];
        return s;
    }

    // ---- 各种块里的记录 ----

    void type_record(unsigned code, const std::vector<uint64_t> &ops)
    {
        Type t;
        switch (code) {
        case 1: return; // NUMENTRY
        case 2: t.kind = TypeKind::Void; break;
        case 3: t.kind = TypeKind::Float; break;
        case 4: t.kind = TypeKind::Double; break;
        case 5: t.kind = TypeKind::Label; break;
        case 6: t.kind = TypeKind::Struct; break; // OPAQUE
        case 7: t.kind = TypeKind::Int, t.bits = ops.empty() ? 0 : (unsigned)ops[0]; break;
        case 8: // POINTER [指向的类型, 地址空间]：地址空间记在 bits（groupshared 是 3）
            t.kind = TypeKind::Pointer, t.elems = { ops.empty() ? NONE : (unsigned)ops[0] };
            t.bits = ops.size() > 1 ? (unsigned)ops[1] : 0;
            break;
        case 10: t.kind = TypeKind::Half; break;
        case 11:
        case 12:
            t.kind = code == 11 ? TypeKind::Array : TypeKind::Vector;
            t.count = ops.size() > 0 ? ops[0] : 0;
            t.elems = { ops.size() > 1 ? (unsigned)ops[1] : NONE };
            break;
        case 16: t.kind = TypeKind::Metadata; break;
        case 18:
        case 20:
            t.kind = TypeKind::Struct;
            for (size_t i = 1; i < ops.size(); i++) t.elems.push_back((unsigned)ops[i]);
            break;
        case 19: return; // STRUCT_NAME：名字给下一个结构，用不上
        case 21:
            t.kind = TypeKind::Function;
            t.vararg = !ops.empty() && ops[0];
            for (size_t i = 1; i < ops.size(); i++) t.elems.push_back((unsigned)ops[i]);
            break;
        default: t.kind = TypeKind::Other; break;
        }
        m.types.push_back(t);
    }

    unsigned constants_type = NONE;
    void constant_record(unsigned code, const std::vector<uint64_t> &ops)
    {
        if (code == 1) { // SETTYPE
            constants_type = ops.empty() ? NONE : (unsigned)ops[0];
            return;
        }
        Constant c;
        switch (code) {
        case 2: c.kind = Constant::Null; break;
        case 3: c.kind = Constant::Undef; break;
        case 4: c.kind = Constant::Int, c.bits = ops.empty() ? 0 : (uint64_t)decode_signed(ops[0]); break;
        case 6: c.kind = Constant::Float, c.bits = ops.empty() ? 0 : ops[0]; break;
        case 7: c.kind = Constant::Aggregate, c.elems = ops; break;
        case 22: c.kind = Constant::Data, c.elems = ops; break;
        case 12:   // CE_GEP
        case 20: { // CE_INBOUNDS_GEP [源类型?, (类型, 值)…]：elems 留下指针和各个下标的值编号
            c.kind = Constant::Gep;
            for (size_t i = ops.size() % 2; i + 1 < ops.size(); i += 2) c.elems.push_back(ops[i + 1]);
            break;
        }
        case 11: // CE_CAST [做法, 原类型, 原值]：bits 是做法（11 是 bitcast），elems 留原值
            if (ops.size() >= 3) {
                c.kind = Constant::Cast, c.bits = ops[0], c.elems = { ops[2] };
                break;
            }
            c.kind = Constant::Other, c.elems = ops;
            break;
        default: c.kind = Constant::Other, c.elems = ops; break;
        }
        m.values.push_back({ Value::Constant, constants_type, (unsigned)m.constants.size() });
        m.constants.push_back(c);
    }

    void module_record(unsigned code, const std::vector<uint64_t> &ops)
    {
        if (code == 1 && !ops.empty() && ops[0] != 1) m.fail("位码版本不是 1（DXIL 用相对编号）");
        if (code == 7) { // GLOBALVAR [类型, 是否常量 | 类型是值的类型 << 1 | 地址空间 << 2, 初值编号 + 1, …]
            Global g;
            unsigned type = ops.empty() ? NONE : (unsigned)ops[0];
            uint64_t flags = ops.size() > 1 ? ops[1] : 0;
            g.constant = flags & 1;
            if (flags & 2) {
                g.type = type;
                g.space = (unsigned)(flags >> 2);
            } else {
                const Type *pt = m.type(type);
                g.type = pt && pt->kind == TypeKind::Pointer && !pt->elems.empty() ? pt->elems[0] : NONE;
                g.space = pt ? pt->bits : 0;
            }
            if (ops.size() > 2 && ops[2]) g.init = (unsigned)ops[2] - 1;
            Type pt;
            pt.kind = TypeKind::Pointer;
            pt.elems = { g.type };
            pt.bits = g.space;
            m.values.push_back({ Value::Global, m.find_type(pt), (unsigned)m.globals.size() });
            m.globals.push_back(g);
        } else if (code == 8) { // FUNCTION [类型, 调用约定, 只是声明, …]
            Function f;
            unsigned type = ops.empty() ? NONE : (unsigned)ops[0];
            const Type *t = m.type(type);
            if (t && t->kind == TypeKind::Pointer) type = t->elems[0]; // 老写法：存的是函数指针类型
            f.type = type;
            f.proto = ops.size() > 2 && ops[2];
            f.value = (unsigned)m.values.size();
            if (!f.proto) with_body.push_back((unsigned)m.functions.size());
            m.values.push_back({ Value::Function, type, (unsigned)m.functions.size() });
            m.functions.push_back(f);
        }
    }

    void metadata_record(unsigned code, const std::vector<uint64_t> &ops, std::string &pending_name)
    {
        Metadata md;
        switch (code) {
        case 1: md.kind = Metadata::String, md.text = chars(ops); break;
        case 2: md.kind = Metadata::Value, md.value = ops.size() > 1 ? (unsigned)ops[1] : NONE; break;
        case 3:
        case 5:
            md.kind = Metadata::Node;
            for (uint64_t op : ops) md.ops.push_back(op ? (unsigned)op - 1 : NONE);
            break;
        case 4: pending_name = chars(ops); return;
        case 10: {
            std::vector<unsigned> nodes;
            for (uint64_t op : ops) nodes.push_back((unsigned)op);
            m.named[pending_name] = nodes;
            return;
        }
        case 6: // KIND [编号, 名字]
            if (!ops.empty() && chars(ops, 1) == "dx.precise") precise_kind = (unsigned)ops[0];
            return;
        default: md.kind = Metadata::Other; break;
        }
        m.metadata.push_back(md);
    }

    // ---- 函数体 ----

    unsigned next_value() const { return (unsigned)m.values.size(); }

    // 相对编号的值；往前引用（还没定义）时后面跟着类型
    bool value_and_type(const std::vector<uint64_t> &ops, size_t &slot, unsigned &value, unsigned &type)
    {
        if (slot >= ops.size()) return false;
        unsigned now = next_value();
        value = now - (unsigned)ops[slot++];
        if (value < now) type = m.type_of(value);
        else {
            if (slot >= ops.size()) return false;
            type = (unsigned)ops[slot++];
        }
        return true;
    }
    bool value_only(const std::vector<uint64_t> &ops, size_t &slot, unsigned &value)
    {
        if (slot >= ops.size()) return false;
        value = next_value() - (unsigned)ops[slot++];
        return true;
    }

    unsigned bool_type() { return m.find_type([] { Type t; t.kind = TypeKind::Int; t.bits = 1; return t; }()); }

    bool instruction(unsigned code, const std::vector<uint64_t> &ops)
    {
        Inst inst;
        inst.code = code;
        size_t slot = 0;
        unsigned v = NONE, t = NONE;
        switch (code) {
        case 1: m.blocks = ops.empty() ? 0 : (unsigned)ops[0]; return true; // DECLAREBLOCKS
        case 2: {                                                            // BINOP [a, b, 子号, 标志?]
            unsigned b;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, b) || slot >= ops.size()) return m.fail("BINOP 读坏了");
            inst.args = { v, b };
            inst.opcode = (unsigned)ops[slot++];
            inst.type = t;
            inst.exact = slot >= ops.size() || !(ops[slot] & 1); // 标志的最低位是 fast（LLVM 位码的 FastMathFlags）；整数的不看这一项
            break;
        }
        case 3: // CAST [值, 目标类型, 子号]
            if (!value_and_type(ops, slot, v, t) || slot + 1 >= ops.size()) return m.fail("CAST 读坏了");
            inst.args = { v };
            inst.type = (unsigned)ops[slot];
            inst.opcode = (unsigned)ops[slot + 1];
            break;
        case 10: // RET [值?]
            if (!ops.empty()) {
                if (!value_and_type(ops, slot, v, t)) return m.fail("RET 读坏了");
                inst.args = { v };
            }
            break;
        case 11: // BR [真, 假, 条件] 或 [去]
            inst.extra.assign(ops.begin(), ops.begin() + (ops.size() > 2 ? 2 : ops.size()));
            if (ops.size() > 2) inst.args = { next_value() - (unsigned)ops[2] };
            break;
        case 15: break; // UNREACHABLE
        case 9:         // CMP（老写法，同 CMP2）
        case 28: {      // CMP2 [a, b, 谓词, 标志?]
            unsigned b;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, b) || slot >= ops.size()) return m.fail("CMP2 读坏了");
            inst.args = { v, b };
            inst.opcode = (unsigned)ops[slot];
            inst.exact = slot + 1 >= ops.size() || !(ops[slot + 1] & 1); // 同 BINOP
            const Type *operand = m.type(t);
            if (operand && operand->kind == TypeKind::Vector) {
                Type vt;
                vt.kind = TypeKind::Vector;
                vt.count = operand->count;
                vt.elems = { bool_type() };
                inst.type = m.find_type(vt);
            } else {
                inst.type = bool_type();
            }
            break;
        }
        case 29: { // VSELECT [真, 假, 条件]
            unsigned b, c, ct;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, b) || !value_and_type(ops, slot, c, ct)) return m.fail("SELECT 读坏了");
            inst.args = { c, v, b };
            inst.type = t;
            break;
        }
        case 26: { // EXTRACTVAL [聚合, 下标…]
            if (!value_and_type(ops, slot, v, t)) return m.fail("EXTRACTVAL 读坏了");
            inst.args = { v };
            unsigned cur = t;
            for (; slot < ops.size(); slot++) {
                inst.extra.push_back(ops[slot]);
                const Type *ct = m.type(cur);
                if (!ct) return m.fail("EXTRACTVAL 类型不对");
                cur = ct->kind == TypeKind::Struct ? ct->elems.at((size_t)ops[slot]) : ct->elems.at(0);
            }
            inst.type = cur;
            break;
        }
        case 34: { // CALL [属性, 调用约定(带显式类型的标志), 函数类型?, 被调, 参数…]
            if (ops.size() < 3) return m.fail("CALL 读坏了");
            slot = 2;
            unsigned fn_type = NONE;
            if (ops[1] & (1u << 15)) fn_type = (unsigned)ops[slot++];
            unsigned callee_type;
            if (!value_and_type(ops, slot, v, callee_type)) return m.fail("CALL 读坏了");
            if (fn_type == NONE) {
                fn_type = callee_type;
                const Type *pt = m.type(fn_type);
                if (pt && pt->kind == TypeKind::Pointer) fn_type = pt->elems[0];
            }
            const Type *ft = m.type(fn_type);
            if (!ft || ft->kind != TypeKind::Function || ft->elems.empty()) return m.fail("CALL 的函数类型不对");
            inst.callee = v;
            for (size_t i = 1; i < ft->elems.size(); i++) {
                unsigned arg;
                if (!value_only(ops, slot, arg)) return m.fail("CALL 的参数不够");
                inst.args.push_back(arg);
            }
            const Type *ret = m.type(ft->elems[0]);
            if (ret && ret->kind != TypeKind::Void) inst.type = ft->elems[0];
            break;
        }
        case 16: { // PHI [类型, (值, 块)…]：值是有符号的相对编号（最低位是符号），可以往后引用
            if (ops.empty() || ops.size() % 2 == 0) return m.fail("PHI 读坏了");
            inst.type = (unsigned)ops[0];
            for (size_t i = 1; i + 1 < ops.size(); i += 2) {
                uint64_t e = ops[i];
                int64_t relative = (e & 1) ? -(int64_t)(e >> 1) : (int64_t)(e >> 1);
                inst.args.push_back((unsigned)((int64_t)next_value() - relative));
                inst.extra.push_back(ops[i + 1]);
            }
            break;
        }
        case 19: { // ALLOCA [类型, 个数的类型, 个数, 对齐和标志]：第 6 位是「类型就是分配的类型」，否则是指针类型
            if (ops.size() < 4) return m.fail("ALLOCA 读坏了");
            unsigned what = (unsigned)ops[0];
            if (ops[3] & (1u << 6)) {
                Type pt;
                pt.kind = TypeKind::Pointer;
                pt.elems = { what };
                inst.type = m.find_type(pt);
            } else {
                inst.type = what;
            }
            inst.args = { (unsigned)ops[2] }; // 个数（绝对编号）
            break;
        }
        case 20: { // LOAD [指针, 类型?, 对齐, 易变]
            if (!value_and_type(ops, slot, v, t)) return m.fail("LOAD 读坏了");
            inst.args = { v };
            if (ops.size() - slot == 3) inst.type = (unsigned)ops[slot];
            else {
                const Type *pt = m.type(t);
                if (!pt || pt->kind != TypeKind::Pointer) return m.fail("LOAD 的指针类型不对");
                inst.type = pt->elems[0];
            }
            break;
        }
        case 44: { // STORE [指针, 值, 对齐, 易变]
            unsigned value, vt;
            if (!value_and_type(ops, slot, v, t) || !value_and_type(ops, slot, value, vt)) return m.fail("STORE 读坏了");
            inst.args = { v, value };
            break;
        }
        case 43: { // GEP [inbounds, 源类型, 指针, 下标…]（每个都带类型）
            if (ops.size() < 3) return m.fail("GEP 读坏了");
            slot = 2;
            unsigned source = (unsigned)ops[1];
            unsigned pointer_type;
            if (!value_and_type(ops, slot, v, pointer_type)) return m.fail("GEP 读坏了");
            inst.args = { v };
            unsigned cur = source;
            bool first = true;
            while (slot < ops.size()) {
                unsigned index, it;
                if (!value_and_type(ops, slot, index, it)) return m.fail("GEP 读坏了");
                inst.args.push_back(index);
                if (first) { // 第一个下标跨过指针本身，类型不变
                    first = false;
                    continue;
                }
                const Type *ct = m.type(cur);
                if (!ct || ct->elems.empty()) return m.fail("GEP 下标的类型不对");
                if (ct->kind == TypeKind::Struct) {
                    const Constant *c = m.constant(index);
                    uint64_t k = c && c->kind == Constant::Null ? 0 : c && c->kind == Constant::Int ? c->bits : NONE;
                    if (k >= ct->elems.size()) return m.fail("GEP 结构下标不是常量");
                    cur = ct->elems[(size_t)k];
                } else {
                    cur = ct->elems[0];
                }
            }
            const Type *pt = m.type(pointer_type);
            Type result;
            result.kind = TypeKind::Pointer;
            result.elems = { cur };
            result.bits = pt ? pt->bits : 0;
            inst.type = m.find_type(result);
            inst.opcode = (unsigned)ops[0]; // inbounds
            break;
        }
        case 38: { // ATOMICRMW [指针, 值, 运算, 易变, 次序, 范围]
            unsigned value;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, value) || slot >= ops.size()) return m.fail("ATOMICRMW 读坏了");
            inst.args = { v, value };
            inst.opcode = (unsigned)ops[slot];
            const Type *pt = m.type(t);
            if (!pt || pt->kind != TypeKind::Pointer) return m.fail("ATOMICRMW 的指针类型不对");
            inst.type = pt->elems[0];
            break;
        }
        case 46: { // CMPXCHG [指针, 比较值, 新值, 易变, 成功次序, 范围, 失败次序, 弱]：结果是 {值, i1}
            unsigned cmp, ct, desired;
            if (!value_and_type(ops, slot, v, t) || !value_and_type(ops, slot, cmp, ct) || !value_only(ops, slot, desired)) return m.fail("CMPXCHG 读坏了");
            inst.args = { v, cmp, desired };
            Type pair;
            pair.kind = TypeKind::Struct;
            pair.elems = { ct, bool_type() };
            inst.type = m.find_type(pair);
            break;
        }
        case 6: { // EXTRACTELT [向量, 下标]
            unsigned index, it;
            if (!value_and_type(ops, slot, v, t) || !value_and_type(ops, slot, index, it)) return m.fail("EXTRACTELT 读坏了");
            inst.args = { v, index };
            const Type *vt = m.type(t);
            if (!vt || vt->elems.empty()) return m.fail("EXTRACTELT 的类型不对");
            inst.type = vt->elems[0];
            break;
        }
        case 7: { // INSERTELT [向量, 元素, 下标]
            unsigned element, index, it;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, element) || !value_and_type(ops, slot, index, it)) return m.fail("INSERTELT 读坏了");
            inst.args = { v, element, index };
            inst.type = t;
            break;
        }
        case 8: { // SHUFFLEVEC [向量, 向量, 掩码]
            unsigned second, mask, mt;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, second) || !value_and_type(ops, slot, mask, mt)) return m.fail("SHUFFLEVEC 读坏了");
            inst.args = { v, second, mask };
            const Type *vt = m.type(t), *mtype = m.type(mt);
            if (!vt || !mtype || vt->elems.empty()) return m.fail("SHUFFLEVEC 的类型不对");
            Type result;
            result.kind = TypeKind::Vector;
            result.count = mtype->count;
            result.elems = { vt->elems[0] };
            inst.type = m.find_type(result);
            break;
        }
        case 27: { // INSERTVAL [聚合, 值, 下标…]
            unsigned value, vt;
            if (!value_and_type(ops, slot, v, t) || !value_and_type(ops, slot, value, vt)) return m.fail("INSERTVAL 读坏了");
            inst.args = { v, value };
            inst.extra.assign(ops.begin() + (long)slot, ops.end());
            inst.type = t;
            break;
        }
        case 12: { // SWITCH [条件的类型, 条件, 默认块, (值, 块)…]：情况的值是绝对编号
            if (ops.size() < 3) return m.fail("SWITCH 读坏了");
            inst.args = { next_value() - (unsigned)ops[1] };
            inst.extra.assign(ops.begin() + 2, ops.end());
            break;
        }
        case 36: break; // FENCE：没有结果
        default: {
            char why[64];
            snprintf(why, sizeof why, "指令 %u", code);
            inst.extra.assign(ops.begin(), ops.end());
            inst.opcode = NONE; // 记下来，写 Metal 时报「还不会」
            m.body.push_back(inst);
            return true;
        }
        }
        if (inst.type != NONE) {
            inst.value = next_value();
            m.values.push_back({ Value::Instruction, inst.type, (unsigned)m.body.size() });
        }
        m.body.push_back(inst);
        return true;
    }

    // ---- 块 ----

    bool block(unsigned id, unsigned width)
    {
        uint64_t words = bits.read(32);
        size_t end = bits.at + words * 32;
        std::vector<Abbrev> abbrevs = info[id];
        unsigned info_target = 0;
        std::string pending_name;
        size_t values_before_function = 0;
        if (id == 12) { // 函数体：参数先占编号
            if (function_cursor >= with_body.size()) return m.fail("函数体比函数多");
            if (m.body_function != NONE) return m.fail("不止一个函数体");
            m.body_function = with_body[function_cursor++];
            values_before_function = m.values.size();
            const Type *ft = m.type(m.functions[m.body_function].type);
            if (!ft) return m.fail("函数类型不对");
            for (size_t i = 1; i < ft->elems.size(); i++) m.values.push_back({ Value::Argument, ft->elems[i], (unsigned)(i - 1) });
        }
        std::vector<uint64_t> ops;
        while (!bits.fail && bits.at < end && m.error.empty()) {
            unsigned abbrev_id = (unsigned)bits.read(width);
            if (abbrev_id == 0) {
                bits.align32();
                break;
            }
            if (abbrev_id == 1) {
                unsigned child = (unsigned)bits.vbr(8);
                unsigned child_width = (unsigned)bits.vbr(4);
                bits.align32();
                if (!block(child, child_width)) return false;
                continue;
            }
            if (abbrev_id == 2) {
                Abbrev made = define_abbrev();
                if (id == 0) info[info_target].push_back(made);
                else abbrevs.push_back(made);
                continue;
            }
            const Abbrev *abbrev = nullptr;
            if (abbrev_id >= 4) {
                if (abbrev_id - 4 >= abbrevs.size()) return m.fail("缩写没定义");
                abbrev = &abbrevs[abbrev_id - 4];
            }
            unsigned code;
            record(abbrev, code, ops);
            if (bits.fail) break;
            switch (id) {
            case 0:
                if (code == 1 && !ops.empty()) info_target = (unsigned)ops[0];
                break;
            case 8: module_record(code, ops); break;
            case 11: constant_record(code, ops); break;
            case 12:
                if (!instruction(code, ops)) return false;
                break;
            case 14: // 模块的名字表 [值编号, 名字]
                if (code == 1 && !ops.empty()) {
                    unsigned value = (unsigned)ops[0];
                    if (value < m.values.size() && m.values[value].kind == Value::Function)
                        m.functions[m.values[value].index].name = chars(ops, 1);
                }
                break;
            case 15: metadata_record(code, ops, pending_name); break;
            case 16: // 挂在指令上的元数据 [第几条指令, (种类, 节点)…]；个数是双数的挂在函数上
                if (code == 11 && ops.size() % 2 && ops[0] < m.body.size())
                    for (size_t k = 1; k + 1 < ops.size(); k += 2)
                        if (ops[k] == precise_kind) m.body[(size_t)ops[0]].exact = true;
                break;
            case 17: type_record(code, ops); break;
            default: break;
            }
        }
        if (bits.fail) return m.fail("位码读到一半断了");
        bits.at = end;
        (void)values_before_function; // 函数结束后值表不用收：DXIL 只有一个函数体
        return m.error.empty();
    }
};

// ---- 元数据里的签名 ----

uint64_t md_int(const Module &m, unsigned md)
{
    if (md >= m.metadata.size() || m.metadata[md].kind != Metadata::Value) return 0;
    const Constant *c = m.constant(m.metadata[md].value);
    return c && c->kind == Constant::Int ? c->bits : 0; // 空常量也是 0
}
std::string md_string(const Module &m, unsigned md)
{
    return md < m.metadata.size() && m.metadata[md].kind == Metadata::String ? m.metadata[md].text : std::string();
}
const std::vector<unsigned> *md_node(const Module &m, unsigned md)
{
    return md < m.metadata.size() && m.metadata[md].kind == Metadata::Node ? &m.metadata[md].ops : nullptr;
}

void read_elements(const Module &m, unsigned list, std::vector<Element> &out)
{
    const std::vector<unsigned> *items = md_node(m, list);
    if (!items) return;
    for (unsigned item : *items) {
        const std::vector<unsigned> *f = md_node(m, item);
        if (!f || f->size() < 10) continue;
        Element e;
        e.id = (unsigned)md_int(m, (*f)[0]);
        e.semantic = md_string(m, (*f)[1]);
        e.component_type = (unsigned)md_int(m, (*f)[2]);
        e.system_value = (unsigned)md_int(m, (*f)[3]);
        if (const std::vector<unsigned> *indices = md_node(m, (*f)[4]))
            for (unsigned i : *indices) e.indices.push_back((unsigned)md_int(m, i));
        e.interpolation = (unsigned)md_int(m, (*f)[5]);
        e.rows = (unsigned)md_int(m, (*f)[6]);
        e.columns = (unsigned)md_int(m, (*f)[7]);
        e.start_row = (unsigned)md_int(m, (*f)[8]);
        e.start_column = (unsigned)md_int(m, (*f)[9]);
        out.push_back(e);
    }
}

// `!dx.resources` 里的资源：四个表 [SRV, UAV, CBV, 采样器]，每一项 [编号, 全局变量, 名字, 空间, 起始寄存器, 个数, …]
// SRV 往后 [形状, 采样数, 附加]，UAV 往后 [形状, 全局一致, 带计数器, 光栅有序, 附加]，CBV 往后 [字节数, 附加]，采样器往后 [种类, 附加]。
// 附加是一串 [标签, 值]：标签 0 是元素的分量类型，1 是结构缓冲一项的字节数
void read_resources(const Module &m, unsigned list, std::vector<Resource> &out)
{
    const std::vector<unsigned> *tables = md_node(m, list);
    if (!tables) return;
    for (unsigned cls = 0; cls < 4 && cls < tables->size(); cls++) {
        const std::vector<unsigned> *items = md_node(m, (*tables)[cls]);
        if (!items) continue;
        for (unsigned item : *items) {
            const std::vector<unsigned> *f = md_node(m, item);
            if (!f || f->size() < 7) continue;
            Resource r;
            r.cls = (ResourceClass)cls;
            r.id = (unsigned)md_int(m, (*f)[0]);
            r.space = (unsigned)md_int(m, (*f)[3]);
            r.lower = (unsigned)md_int(m, (*f)[4]);
            r.count = (unsigned)md_int(m, (*f)[5]);
            unsigned extra = NONE;
            switch (r.cls) {
            case CLASS_SRV: r.shape = (unsigned)md_int(m, (*f)[6]); extra = f->size() > 8 ? (*f)[8] : NONE; break;
            case CLASS_UAV: r.shape = (unsigned)md_int(m, (*f)[6]); extra = f->size() > 10 ? (*f)[10] : NONE; break;
            case CLASS_CBV: r.shape = 13; r.stride = (unsigned)md_int(m, (*f)[6]); break;
            case CLASS_SAMPLER: r.shape = 14; break;
            }
            if (const std::vector<unsigned> *tags = md_node(m, extra))
                for (size_t k = 0; k + 1 < tags->size(); k += 2) {
                    uint64_t tag = md_int(m, (*tags)[k]), value = md_int(m, (*tags)[k + 1]);
                    if (tag == 0) r.element = (unsigned)value;
                    if (tag == 1) r.stride = (unsigned)value;
                }
            r.buffer = r.cls == CLASS_CBV || r.shape == 11 || r.shape == 12; // 类型缓冲（形状 10）在 Metal 里是纹理缓冲，放纹理槽
            out.push_back(r);
        }
    }
    // Metal 里的号：缓冲、纹理、采样器各自从 0 数（缓冲的 16 号起留给顶点缓冲，见 ../kgpu.h）
    unsigned buffers = 0, textures = 0, samplers = 0;
    for (Resource &r : out) r.slot = r.cls == CLASS_SAMPLER ? samplers++ : r.buffer ? buffers++ : textures++;
}

// ---- 3. 写 Metal ----

struct Writer {
    Module &m;
    Shader &s;
    Options options;
    Writer(Module &module, Shader &shader, const Options &how) : m(module), s(shader), options(how) {}
    std::string body;
    std::map<unsigned, unsigned> handles; // CreateHandle 的结果 → 第几个资源
    // 返回结构的 dx.op（读常量缓冲、采样、读缓冲）：结果放进一个向量变量，extractvalue 从里面取。读缓冲的：32 位的在原处一次读完用到的几个分量，64 位的取哪个读哪个
    struct Aggregate {
        std::string var, element; // 变量名、它的分量类型
        std::string buffer, base; // 读缓冲：缓冲名、以 4 字节计的起点
        std::vector<std::string> parts; // 各个成员类型不一样的（比较交换答的 {原值, 成没成}）：一个成员一个变量
        unsigned words = 1;             // 读缓冲：一个分量几个 32 位字（64 位的读是 2）
        bool constant = false;          // 读缓冲：只读的（constant 地址空间）
        unsigned first = 0, count = 0;  // 读缓冲：已经一次读进 var 的是从第几个分量起的几个；count 是 0 就是没先读
    };
    std::map<unsigned, Aggregate> aggregates;
    std::map<unsigned, unsigned> made_by_op; // 值 → 产生它的 dx.op 编号（报缺时说清楚）
    std::set<unsigned> want_depth;           // 被比较采样、还没按深度纹理声明的资源（s.resources 的下标）：翻完按深度纹理重翻一遍
    // 深度纹理读出来只有一个分量：D3D 的 R32_FLOAT 视图答 (r, 0, 0, 1)
    static std::string texel4(const Resource &r, const std::string &x) { return r.depth ? "float4(" + x + ", 0.0f, 0.0f, 1.0f)" : x; }
    bool half_bits = false; // 用到单精度转半精度的位
    bool half_values = false; // 用到半精度转单精度、NaN 的位要留着的
    bool vertex_id = false, instance_id = false, thread_id = false, group_id = false, local_id = false, local_index = false;
    std::set<std::pair<unsigned, unsigned>> wide; // 做 64 位原子的纹理（类、编号）：声明成 ulong 纹理
    std::vector<std::pair<unsigned, std::string>> peeks;    // 从可读写资源里读出来的值、读的是哪一格（资源名和坐标的值号），算 commutes 用
    std::vector<std::pair<const Inst *, std::string>> puts; // 往可读写资源里做的原子操作、做在哪一格
    bool lane_index = false, lane_count = false, front_facing = false, sample_id = false, primitive_id = false, input_coverage = false, target_layer = false, viewport_index = false;
    std::map<unsigned, std::string> pointers; // 指针值 → 能读能写的表达式（g3[i]、a5[2][j]）
    std::set<unsigned> globals_done;
    std::set<unsigned> recast; // 换过类型的指针
    std::map<unsigned, unsigned> recast_from; // 换过类型的指针 → 换之前的那个指针
    std::map<unsigned, unsigned> real_type;   // 落在换过类型的指针上的：那块地方真正的类型（读写时按它转）
    std::string program_scope, prologue; // 程序级的常量表；函数开头的共享内存、局部数组

    std::string type_name(unsigned id)
    {
        const Type *t = m.type(id);
        if (!t) return "void";
        switch (t->kind) {
        case TypeKind::Void: return "void";
        case TypeKind::Half: return "half";
        case TypeKind::Float: return "float";
        case TypeKind::Int:
            return t->bits == 1 ? "bool" : t->bits == 16 ? "short" : t->bits == 64 ? "long" : "int";
        case TypeKind::Vector: return type_name(t->elems[0]) + std::to_string(t->count);
        case TypeKind::Pointer: missing("指针当成值用（PHI、选择、调用参数里的指针）"); return "int";
        default: missing("这种类型（" + std::to_string((int)t->kind) + "）"); return "int";
        }
    }
    void missing(const std::string &what)
    {
        for (const std::string &had : s.missing)
            if (had == what) return;
        s.missing.push_back(what);
    }
    std::string name(unsigned value)
    {
        if (value >= m.values.size()) {
            missing("坏的值编号");
            return "0";
        }
        const Value &v = m.values[value];
        if (v.kind == Value::Constant) {
            const Constant &c = m.constants[v.index];
            const Type *t = m.type(v.type);
            char text[64];
            if (c.kind == Constant::Undef || c.kind == Constant::Null) return type_name(v.type) + "(0)";
            if (c.kind == Constant::Int && t && t->kind == TypeKind::Int) {
                if (t->bits == 1) return c.bits ? "true" : "false";
                // 最小的负数照写是「负号加一个装不下的正数」，会变成 long，按位写；16 位的标上类型，as_type 才认
                if (t->bits == 32 && (int32_t)c.bits == INT32_MIN) return "int(0x80000000u)";
                if (t->bits == 16) snprintf(text, sizeof text, "short(%d)", (int)(int16_t)c.bits);
                else snprintf(text, sizeof text, t->bits == 64 ? "%lldl" : "%lld", (long long)(t->bits == 64 ? (int64_t)c.bits : (int64_t)(int32_t)c.bits));
                return text;
            }
            if (c.kind == Constant::Float && t) {
                if (t->kind == TypeKind::Float) snprintf(text, sizeof text, "as_type<float>(0x%08xu)", (unsigned)c.bits);
                else if (t->kind == TypeKind::Half) snprintf(text, sizeof text, "as_type<half>((ushort)0x%04x)", (unsigned)c.bits);
                else {
                    missing("双精度常量");
                    return "0";
                }
                return text;
            }
            missing("这种常量");
            return "0";
        }
        auto in = inlined.find(value);
        if (in != inlined.end()) return in->second;
        return "v" + std::to_string(value);
    }
    // 只用一次的纯运算不单写一句，名字直接换成它的表达式（括起来）。苹果编译器的时间跟语句数走：
    // 合成的两万个值每 10 个并成一句，编一次 290 → 150 毫秒（v5-51 量的）。条件：只有一处用、用的指令在同一块、不是 PHI 的操作数
    // （PHI 在边上赋值，不在这一块的语句里），表达式不太长（同一个参数有的地方会写好几遍，套几层会翻倍）。
    // 凭什么能挪：纯运算没有副作用；操作数都是 SSA 的变量，这一块执行的这一趟里不会再被赋值；读内存、原子、导数、波运算不内联。
    std::unordered_map<unsigned, std::string> inlined;
    std::vector<unsigned> use_count, use_block;
    std::vector<bool> phi_use;
    unsigned current_block = 0;
    void count_uses(unsigned block, const Inst &inst)
    {
        for (unsigned a : inst.args) {
            if (a >= m.values.size()) continue;
            if (use_count.size() < m.values.size()) {
                use_count.assign(m.values.size(), 0);
                use_block.assign(m.values.size(), NONE);
                phi_use.assign(m.values.size(), false);
            }
            if (use_count[a]++ == 0) use_block[a] = block;
            else if (use_block[a] != block) use_block[a] = NONE;
            if (inst.code == 16) phi_use[a] = true;
        }
    }
    // 整个表达式就是一次调用或一次转换（名字后面一对括号一直到末尾，像 float(...)、as_type<int>(...)、fma(...)）：本身结合得最紧，不用再括。
    // 不只是省字：括起来的 (float((int(v1)))) 后面跟 * 或 - 时，C++ 把括号里的当成类型（返回 float 的函数类型）、把后面的当成解引用，
    // 编不过（v5-61：影之刃零的 3 个着色器，先转整数再转回浮点的截断）。
    static bool is_one_call(const std::string &expr)
    {
        size_t at = 0;
        while (at < expr.size() && (isalnum((unsigned char)expr[at]) || expr[at] == '_' || expr[at] == '<' || expr[at] == '>' || expr[at] == ':')) at++;
        if (at == 0 || at >= expr.size() || expr[at] != '(' || !(isalpha((unsigned char)expr[0]) || expr[0] == '_')) return false;
        int depth = 0;
        for (size_t i = at; i < expr.size(); i++) {
            if (expr[i] == '(') depth++;
            else if (expr[i] == ')' && --depth == 0) return i + 1 == expr.size();
        }
        return false;
    }
    void define(unsigned value, const std::string &type, const std::string &expr)
    {
        if (value < use_count.size() && use_count[value] == 1 && use_block[value] == current_block && !phi_use[value] && expr.size() <= 160) {
            inlined[value] = is_one_call(expr) ? expr : "(" + expr + ")";
            return;
        }
        body += "    " + type + " " + name(value) + " = " + expr + ";\n";
    }
    // 整个着色器默认精确（见 exact()）时，浮点运算走这里：程序不要求精确的那几条，句尾做个记号，最后框起来放开（loosen）。
    // 不要求精确的句子里不能并进要求精确的算式：要求精确的、用它的那一条不要求，就单写一句；万一还是并进来了，整句按精确算
    std::vector<bool> loose_use; // 值 → 用它的有不要求精确的浮点运算
    std::set<unsigned> tight;    // 并进别处、里面有要求精确的运算的值
    void define_real(const Inst &inst, const std::string &type, const std::string &expr)
    {
        if (!strict) return define(inst.value, type, expr);
        bool hard = inst.exact;
        for (unsigned a : inst.args) hard = hard || tight.count(a);
        if (inst.exact && inst.value < loose_use.size() && loose_use[inst.value]) {
            body += "    " + type + " " + name(inst.value) + " = " + expr + ";\n";
            return;
        }
        size_t before = body.size();
        define(inst.value, type, expr);
        if (body.size() == before) {
            if (hard) tight.insert(inst.value);
        } else if (!hard) body.insert(body.size() - 1, 1, LOOSE);
    }
    static constexpr char LOOSE = 1;
    // 做了记号的句子，挨着的框成一段，里面用 Metal 默认的快速数学
    static std::string loosen(const std::string &code)
    {
        std::string out, run;
        auto flush = [&] {
            if (!run.empty()) out += "{\n#pragma METAL fp math_mode(fast)\n#pragma METAL fp contract(fast)\n" + run + "}\n";
            run.clear();
        };
        for (size_t at = 0; at < code.size();) {
            size_t end = code.find('\n', at);
            if (end == std::string::npos) end = code.size();
            if (end > at && code[end - 1] == LOOSE) {
                // 「类型 名字 = 算式;」：声明留在框外面，后面的句子还要用它
                std::string line = code.substr(at, end - 1 - at);
                size_t start = line.find_first_not_of(' '), equals = line.find(" = "), gap = equals == std::string::npos ? equals : line.rfind(' ', equals - 1);
                if (gap != std::string::npos && gap > start) {
                    out += line.substr(0, equals) + ";\n";
                    line = line.substr(0, start) + line.substr(gap + 1);
                }
                run += line + '\n';
            }
            else {
                flush();
                out.append(code, at, end - at), out += '\n';
            }
            at = end + 1;
        }
        flush();
        return out;
    }
    // 把一个 32 位的表达式当无符号整数写。来回转换、常数写短一点都试过：运行、编译的时间量不出变化，译文却全变了，系统按源码存的编好的着色器跟着作废，不值
    static std::string as_uint(const std::string &x) { return "as_type<uint>(" + x + ")"; }
    std::string word(unsigned value) { return as_uint(name(value)); }
    // 签名里那一项在 Metal 结构里叫什么
    static std::string field(const char *prefix, unsigned id) { return std::string(prefix) + std::to_string(id); }
    // 签名里一项占几行（TEXCOORD0 到 TEXCOORD3 合成一项）：每行是结构里单独一个字段，各带自己的语义编号
    static std::string row_field(const char *prefix, const Element &e, uint64_t row)
    {
        return field(prefix, e.id) + (row ? "_" + std::to_string(row) : std::string());
    }
    // 读、写哪一行：行号是常量直接是那个字段，不是常量按行号挑（行号从这一项的第一行数起）
    std::string row_pick(const char *prefix, const Element &e, uint64_t row, const std::string &row_value, const char *where)
    {
        if (row != NONE) return std::string(where) + row_field(prefix, e, row);
        std::string r = "as_type<uint>(" + row_value + ")", pick = std::string(where) + row_field(prefix, e, e.rows - 1);
        for (unsigned k = e.rows - 1; k-- > 0;)
            pick = "(" + r + " == " + std::to_string(k) + "u ? " + where + row_field(prefix, e, k) + " : " + pick + ")";
        return pick;
    }
    const Element *element(const std::vector<Element> &list, uint64_t id)
    {
        for (const Element &e : list)
            if (e.id == id) return &e;
        return nullptr;
    }
    std::string element_type(const Element &e)
    {
        switch (e.component_type) {
        case 9: return "float";
        case 13: case 14: return "float"; // snorm、unorm float：着色器里就是浮点，转换由视图的格式做（Metal 的纹理一样）
        case 8: return "half";
        case 11: case 12: return "half";
        case 4: return "int";
        case 5: return "uint";
        case 1: return "bool";
        default: missing("签名里这种分量类型（" + std::to_string(e.component_type) + "）"); return "float";
        }
    }

    // 整数常量的值；零在位码里存成「空」常量。不是常量答 NONE
    uint64_t int_constant(unsigned value) const
    {
        const Constant *c = m.constant(value);
        if (!c) return NONE;
        if (c->kind == Constant::Null) return 0;
        return c->kind == Constant::Int ? c->bits : NONE;
    }

    std::string resource_name(const Resource &r)
    {
        if (!r.heap.empty()) return r.heap + (r.cls == CLASS_SAMPLER ? ".s" : r.buffer ? ".p" : ".t");
        static const char *const prefix[] = { "t", "u", "cb", "smp" };
        return prefix[r.cls] + std::to_string(r.id);
    }
    // 类型缓冲凑整多出来的元素数、缓冲视图的字节数：绑上的经 kshift 数组，堆里的在描述符那一格里
    std::string typed_shift(const Resource &r)
    {
        if (!r.heap.empty()) return "(" + r.heap + ".meta >> 24)";
        return "kshift[" + std::to_string(r.slot) + "]";
    }
    std::string buffer_bytes(const Resource &r)
    {
        if (!r.heap.empty()) return r.heap + ".size";
        sized.insert(r.slot);
        return "kshift[" + std::to_string(BUFFER_SIZE_BASE + r.slot) + "]";
    }
    // 无绑定：从堆里取的资源按样子归到一种视角（一个结构、一个缓冲槽）
    std::deque<Resource> heap_resources;
    std::map<unsigned, std::pair<std::string, bool>> heap_index; // CreateHandleFromHeap 的值 → {下标, 是采样器堆}
    std::map<unsigned, unsigned> heap_handles;                   // AnnotateHandle 的值 → heap_resources 里第几个
    std::map<std::string, std::pair<std::string, unsigned>> heap_view_of; // 成员的 Metal 写法 → {视角名, 槽}
    std::string heap_structs;
    std::string heap_view(const std::string &member, bool samplers)
    {
        auto at = heap_view_of.find(member);
        if (at != heap_view_of.end()) return at->second.first;
        unsigned slot = HEAP_SLOT_TOP - (unsigned)heap_view_of.size();
        if (slot < HEAP_SLOT_BOTTOM) {
            missing("无绑定资源的样子太多");
            slot = HEAP_SLOT_BOTTOM;
        }
        std::string view = "kh" + std::to_string(heap_view_of.size());
        heap_view_of[member] = { view, slot };
        heap_structs += "struct K" + view + " {\n    " + member + ";\n    ulong offset;\n    ulong object;\n    uint size;\n    uint meta;\n};\n";
        s.heap_views.push_back({ slot, samplers });
        heap_params.push_back("constant K" + view + " *" + view + " [[buffer(" + std::to_string(slot) + ")]]");
        return view;
    }
    std::vector<std::string> heap_params;
    std::string component(unsigned type)
    {
        switch (type) {
        case 9: return "float";
        case 13: case 14: return "float"; // snorm、unorm float：着色器里就是浮点，转换由视图的格式做（Metal 的纹理一样）
        case 8: return "half";
        case 11: case 12: return "half";
        case 4: return "int";
        case 5: return "uint";
        case 2: return "short"; // 开了 16 位类型时的 int16_t、uint16_t 纹理（Metal 的 short、ushort 纹理一样）
        case 3: return "ushort";
        default: missing("资源的这种分量类型（" + std::to_string(type) + "）"); return "float";
        }
    }
    // 资源在 Metal 函数参数里怎么写
    std::string resource_parameter(const Resource &r)
    {
        std::string n = resource_name(r), slot = std::to_string(r.slot);
        if (r.cls == CLASS_CBV) return "constant uint4 *" + n + " [[buffer(" + slot + ")]]";
        if (r.cls == CLASS_SAMPLER) return "sampler " + n + " [[sampler(" + slot + ")]]";
        if (r.buffer) return std::string(r.cls == CLASS_UAV ? "device uint *" : "constant uint *") + n + " [[buffer(" + slot + ")]]";
        std::string kind;
        switch (r.shape) {
        case 10: kind = "texture_buffer"; break; // 类型缓冲：格式在描述符里，读的时候照格式转（Metal 的纹理缓冲一样）
        case 1: // 一维的一律当高 1 的二维：Metal 的一维纹理不能带 mip、不能当渲染目标（gpu.mm 的 texture_descriptor 也这么建）
        case 2: kind = "texture2d"; break;
        case 4: kind = "texture3d"; break;
        case 5: kind = "texturecube"; break;
        case 6:
        case 7: kind = "texture2d_array"; break;
        case 9: kind = "texturecube_array"; break;
        case 3: kind = "texture2d_ms"; break;
        case 8: kind = "texture2d_ms_array"; break;
        default: missing("这种资源（形状 " + std::to_string(r.shape) + "）"); kind = "texture2d"; break;
        }
        if (r.depth) { // 被比较采样过：Metal 的深度纹理（绑上去的是深度格式的纹理，见 gpu.mm 的视图：深度纹理不换格式）
            const char *d = r.shape == 7 ? "depth2d_array" : r.shape == 5 ? "depthcube" : r.shape == 9 ? "depthcube_array" : "depth2d";
            return std::string(d) + "<float> " + n + " [[texture(" + slot + ")]]";
        }
        // 可读写的纹理 Metal 一个函数最多 8 个；只写不读的声明成只写，不占这个数（生成 mip 那类着色器一次写十几级）
        bool only_written = r.cls == CLASS_UAV && r.shape != 10 && r.heap.empty() && !wide.count(std::make_pair((unsigned)r.cls, r.id)) && body.find(n + ".read(") == std::string::npos &&
                            body.find(n + ".atomic") == std::string::npos && body.find("KREAD_" + n) == std::string::npos && body.find(n + ".fence") == std::string::npos;
        std::string access = only_written ? ", access::write" : r.cls == CLASS_UAV ? ", access::read_write" : r.shape == 10 ? ", access::read" : "";
        std::string elem = wide.count(std::make_pair((unsigned)r.cls, r.id)) ? "ulong" : component(r.element); // 64 位原子的纹理（RG32Uint）当 ulong 看
        return kind + "<" + elem + access + "> " + n + " [[texture(" + slot + ")]]";
    }
    const Resource *handle(unsigned value)
    {
        auto heap = heap_handles.find(value);
        if (heap != heap_handles.end()) return &heap_resources[heap->second];
        auto at = handles.find(value);
        if (at == handles.end()) {
            missing("资源句柄不是直接从 CreateHandle 来的");
            return nullptr;
        }
        return &s.resources[at->second];
    }
    // 采样、读纹理的坐标：按形状取几个分量，数组的层号单独给
    bool coordinates(const Resource &r, const Inst &inst, size_t first, bool integer, std::string &coord, std::string &layer)
    {
        unsigned dims = 0;
        bool array = false;
        switch (r.shape) {
        case 1: dims = 1; break;
        case 2: dims = 2; break;
        case 4: case 5: dims = 3; break;
        case 6: dims = 1, array = true; break;
        case 7: dims = 2, array = true; break;
        case 9: dims = 3, array = true; break;
        case 3: dims = 2; break;
        case 8: dims = 2, array = true; break;
        default: missing("这种纹理的坐标（形状 " + std::to_string(r.shape) + "）"); return false;
        }
        std::string type = integer ? "uint" : "float";
        auto c = [&](unsigned i) { return integer ? word(inst.args[first + i]) : name(inst.args[first + i]); };
        coord = dims == 1 ? c(0) : type + std::to_string(dims) + "(" + c(0) + ", " + c(1) + (dims == 3 ? ", " + c(2) : std::string()) + ")";
        layer.clear();
        if (array) layer = integer ? c(dims) : "uint(rint(" + c(dims) + "))"; // D3D：层号四舍五入到最近的整数
        if (dims == 1) coord = type + "2(" + coord + (integer ? ", 0u)" : ", 0.5f)"); // 一维的是高 1 的二维（见 resource_parameter）
        return true;
    }
    // 跨道读值的函数（simd_shuffle、simd_broadcast_first、quad_shuffle_xor）不收 bool：转成 uint 读完再转回来
    std::string lanes_of(unsigned type, const std::string &call, const std::string &value, const std::string &rest)
    {
        if (type_name(type) == "bool") return "bool(" + call + "uint(" + value + ")" + rest + ")";
        return call + value + rest;
    }
    // 可读写的 uint 纹理可能因为后面有 64 位原子要声明成 ulong（RG32Uint 当一个 ulong）：读写经宏，最后看它是不是再定
    std::set<std::string> wide_candidates;
    bool maybe_wide(const Resource &r)
    {
        if (r.cls != CLASS_UAV || r.buffer || component(r.element) != "uint" || !r.heap.empty()) return false; // 描述符堆里取的不做 64 位原子（下面报缺）
        wide_candidates.insert(resource_name(r));
        return true;
    }
    // 这个值有没有被别的指令用到
    bool used(unsigned value)
    {
        for (const Inst &i : m.body)
            for (unsigned a : i.args)
                if (a == value) return true;
        return false;
    }
    // 每个值被哪几条指令用到（m.body 的下标）
    std::vector<std::vector<unsigned>> users;
    void find_users()
    {
        users.assign(m.values.size(), {});
        for (size_t i = 0; i < m.body.size(); i++)
            for (unsigned a : m.body[i].args)
                if (a < users.size() && (users[a].empty() || users[a].back() != i)) users[a].push_back((unsigned)i);
    }
    // 这个小数要是 NaN，它的位（安静的还是发信号的、尾数里装了什么）谁也看不到：每个用它的地方都是算术或比较
    // （IEEE 754：算术答安静的 NaN，比较不看尾数），或者原样递给同样看不到的（选择、PHI）。
    bool nan_hidden(unsigned value)
    {
        std::vector<unsigned> todo = { value };
        std::set<unsigned> seen = { value };
        while (!todo.empty()) {
            unsigned at = todo.back();
            todo.pop_back();
            for (unsigned u : users[at]) {
                const Inst &inst = m.body[u];
                if (inst.code == 2 || inst.code == 28) continue; // 四则（取负也写成减）、比较：答案是哪一个 NaN 没有规定，真 Windows 的软件适配器给的是它处理器的样子（pack_halves 问过）
                if (inst.code == 3 && (inst.opcode == 3 || inst.opcode == 4)) continue; // 转成整数
                if (inst.code == 16 || inst.code == 29) { // PHI、选择
                    if (seen.insert(inst.value).second) todo.push_back(inst.value);
                    continue;
                }
                if (inst.code != 34 || inst.args.empty()) return false;
                uint64_t op = int_constant(inst.args[0]); // 7 夹到 0～1、8 到 11 问是不是 NaN 这类、12 到 29 一元函数、46 乘加、54 到 56 点积；取绝对值、取大取小会原样留着，不算
                if ((op >= 7 && op <= 29) || op == 46 || (op >= 54 && op <= 56)) continue;
                return false;
            }
        }
        return true;
    }
    // 读缓冲答的四个分量里用到了哪几个（最低位是第 0 个）
    std::unordered_map<unsigned, unsigned> pulled;
    void count_pulled()
    {
        for (const Inst &inst : m.body)
            if (inst.code == 26 && inst.extra.size() == 1 && inst.extra[0] < 4) pulled[inst.args[0]] |= 1u << inst.extra[0];
    }
    // 读缓冲：用到的几个分量在读的地方一次读出来（packed_uintN 只按 4 字节对齐）。一个个读的，苹果编译器有时合并、有时不合并
    // （小程序里两种都量到过，没合并的慢约两成；原因没查清），一次读完就不靠它。程序在读和取分量之间写了同一个缓冲的，一次读也才对。后面分支里才用的分量也一起读：留到那里再读，量过慢一成多
    void buffer_load(unsigned value, const Resource &r, const std::string &base, unsigned words)
    {
        std::string v = name(value);
        unsigned mask = pulled.count(value) ? pulled[value] : 0, first = 0, last = 3;
        if (!mask) return; // 一个都没用
        while (!(mask & (1u << first))) first++;
        while (!(mask & (1u << last))) last--;
        Aggregate a = { v, "uint", resource_name(r), v, {}, words, r.cls != CLASS_UAV };
        if (words != 1) {
            body += "    uint " + v + " = " + base + ";\n";
            aggregates[value] = a;
            return;
        }
        a.first = first, a.count = last - first + 1;
        std::string at = base + (first ? " + " + std::to_string(first) : std::string());
        if (a.count == 1) body += "    uint " + v + " = " + a.buffer + "[" + at + "];\n";
        else {
            std::string n = std::to_string(a.count);
            body += "    uint" + n + " " + v + " = uint" + n + "(*(" + (r.cls == CLASS_UAV ? "device" : "constant") + " packed_uint" + n + " *)&" + a.buffer + "[" + at + "]);\n";
        }
        aggregates[value] = a;
    }
    // 写缓冲：连着的几个分量一次写。at 是起点的变量
    void buffer_store(const Resource &r, const std::string &at, const Inst &inst, size_t values, uint64_t mask)
    {
        for (unsigned k = 0; k < 4;) {
            if (!(mask & (1u << k))) {
                k++;
                continue;
            }
            unsigned end = k;
            std::string list;
            for (; end < 4 && (mask & (1u << end)); end++) list += (end > k ? ", " : "") + word(inst.args[values + end]);
            std::string n = std::to_string(end - k), where = resource_name(r) + "[" + at + " + " + std::to_string(k) + "]";
            if (end - k == 1) body += "    " + where + " = " + list + ";\n";
            else body += "    *(device packed_uint" + n + " *)&" + where + " = packed_uint" + n + "(" + list + ");\n";
            k = end;
        }
    }
    // 纹理、类型缓冲上的原子：坐标（和层号）从第 first 个参数起
    bool texture_target(const Resource &r, const Inst &inst, size_t first, std::string &target)
    {
        if (r.shape == 10) {
            target = "(" + word(inst.args[first]) + " + " + typed_shift(r) + ")";
            return true;
        }
        std::string coord, layer;
        if (!coordinates(r, inst, first, true, coord, layer)) return false;
        target = coord + (layer.empty() ? "" : ", " + layer);
        return true;
    }
    // 采样的偏移：都是 0 或没给就不带
    std::string offsets(const Inst &inst, size_t first, unsigned dims)
    {
        bool any = false;
        std::string list;
        for (unsigned i = 0; i < dims; i++) {
            const Constant *c = m.constant(inst.args[first + i]);
            uint64_t v = int_constant(inst.args[first + i]);
            if (!c) {
                missing("采样偏移不是常量");
                return "";
            }
            if (c->kind != Constant::Undef && v) any = true;
            list += (i ? ", " : "") + (c->kind == Constant::Undef ? std::string("0") : name(inst.args[first + i]));
        }
        return any ? ", int" + std::to_string(std::max(dims, 2u)) + "(" + list + (dims == 1 ? ", 0)" : ")") : "";
    }
    void settle_commutes()
    {
        if (peeks.empty() || !s.commutes) return;
        makers.assign(m.values.size(), nullptr);
        for (const Inst &inst : m.body)
            if (inst.value < makers.size()) makers[inst.value] = &inst;
        if (s.commutes < 5 || !std::all_of(peeks.begin(), peeks.end(), [&](const auto &one) { return only_a_look(one.first, one.second); })) s.commutes = 0;
    }
    std::vector<const Inst *> makers; // 每个值是哪条指令算出来的
    const Inst *made(unsigned value) const { return value < makers.size() ? makers[value] : nullptr; }
    static bool ends_block(const Inst &inst) { return inst.code == 10 || inst.code == 11 || inst.code == 12 || inst.code == 15; } // 返回、跳转、多路跳转、不可达
    static std::vector<uint64_t> goes_to(const Inst &inst)
    {
        if (inst.code == 11) return inst.extra;
        std::vector<uint64_t> to;
        for (size_t k = 0; inst.code == 12 && k < inst.extra.size(); k += 2) to.push_back(inst.extra[k]); // [默认块, 值, 块, 值, 块…]
        return to;
    }
    // 用到这个值的只有一条指令、只用一回，就答它
    const Inst *only_use(unsigned value) const
    {
        const Inst *found = nullptr;
        for (const Inst &inst : m.body)
            for (unsigned one : inst.args)
                if (one == value) {
                    if (found) return nullptr;
                    found = &inst;
                }
        return found;
    }
    // 取的是自己的数组（不是组内共享的）里的一格：答那个数组
    const Inst *own_array(const Inst *at) const
    {
        const Inst *array = at && at->code == 43 && at->args.size() == 3 ? made(at->args[0]) : nullptr;
        return array && array->code == 19 ? array : nullptr;
    }
    // 只为省事先看一眼：「这一格里的数已经不比我小了，就不写」。取大取小本来也会答原来那个，所以看到旧的顶多白写一次，几次换着次序做还是一样。
    // 认的只有一种写法，每一样都要对上，差一点都不算（以前按「哪些写法有毒」一样样排除，审查挑一遍就多一种漏的）：
    //   看到的数只拿去按大小比一次，比的结果只拿去跳转；
    //   不过的那条路上，格子里的数一定不比要写的小（取小的反过来）：和它比的就是要写的数，64 位的是高 32 位。高半截正好相等时留下哪个低半截看先后；
    //   过的那条路上只多一次写，写的就是看的那一格：别的不写、不返回、不绕回来，最后走到不过的那条路上，汇合的地方没有哪个值看是从哪条路来的；
    //   自己的小数组（虚幻算透明度用的）可以存，只要那条路外面不碰它
    // 看好几次的（虚幻的阴影光栅两种画法各看各的、各写各的）一次一次地证
    bool only_a_look(unsigned peek, const std::string &where) const
    {
        const unsigned kind = s.commutes - 1; // AtomicBinOp：4 有符号取小、5 有符号取大、6 无符号取小、7 无符号取大
        const Inst *part = only_use(peek), *look = part && part->code == 26 && part->extra.size() == 1 ? only_use(part->value) : nullptr;
        if (!look || (look->code != 28 && look->code != 9)) return false;
        // 34 到 41：无符号的大于、大于等于、小于、小于等于，再是有符号的四个。换成「看到的数在左边」
        const unsigned how = look->opcode;
        if (how < 34 || how > 41 || (how >= 38) != (kind < 6)) return false;
        const bool left = look->args[0] == part->value, big = kind & 1;
        const bool more = ((how - 34) % 4 < 2) == left; // 真的那条路上知道：看到的数大（或相等）
        const Inst *jump = only_use(look->value);
        if (!jump || jump->code != 11 || jump->extra.size() != 2) return false;
        const uint64_t past = jump->extra[more == big ? 0 : 1], into = jump->extra[more == big ? 1 : 0];

        // 过的那条路
        std::vector<size_t> starts = { 0 }; // 每一块从第几条起
        for (size_t i = 0; i < m.body.size(); i++)
            if (ends_block(m.body[i])) starts.push_back(i + 1);
        const size_t from = (size_t)(std::upper_bound(starts.begin(), starts.end(), (size_t)(jump - m.body.data())) - starts.begin()) - 1;
        std::set<uint64_t> inside = { into };
        std::set<const Inst *> arrays;
        const Inst *write = nullptr;
        for (std::vector<uint64_t> next = { into }; !next.empty();) {
            const uint64_t block = next.back();
            next.pop_back();
            if (block == past || block == from || block + 1 >= starts.size()) return false;
            for (size_t i = starts[(size_t)block]; i < starts[(size_t)block + 1]; i++) {
                const Inst &inst = m.body[i];
                if (inst.code == 10 || inst.code == 15 || inst.code == 45 || inst.code == 46 || inst.code == 59 || inst.code == 38) return false; // 返回、不可达、组内共享的原子
                if (inst.code == 44) {
                    const Inst *array = own_array(made(inst.args[0]));
                    if (!array) return false;
                    arrays.insert(array);
                }
                if (std::find(puts.begin(), puts.end(), std::make_pair(&inst, where)) != puts.end() && !write) {
                    write = &inst;
                    continue;
                }
                if (inst.code == 34) { // 又一次写、写的是别处、组内屏障、看别的线程在不在的（谁进来了会变）
                    const Value *callee = inst.callee < m.values.size() ? &m.values[inst.callee] : nullptr;
                    const std::string fn = callee && callee->kind == Value::Function ? m.functions[callee->index].name : std::string();
                    if (fn.rfind("dx.op.", 0) != 0 || fn.find("atomic") != std::string::npos || fn.find("barrier") != std::string::npos || fn.find("ave") != std::string::npos || fn.find("uad") != std::string::npos) return false;
                }
                if (!ends_block(inst)) continue;
                for (uint64_t to : goes_to(inst))
                    if (to != past && inside.insert(to).second) next.push_back(to);
            }
        }
        for (size_t block = 0; !arrays.empty() && block + 1 < starts.size(); block++) // 数组别处不许碰
            for (size_t i = starts[block]; i < starts[block + 1]; i++) {
                const Inst &inst = m.body[i];
                for (size_t k = 0; k < inst.args.size(); k++) {
                    const Inst *of = made(inst.args[k]);
                    if (inst.code != 43 && arrays.count(of)) return false; // 不是取一格的地址，是拿整个的地址去做别的
                    if (arrays.count(own_array(of)) && (k || (inst.code != 20 && inst.code != 44) || !inside.count(block))) return false;
                }
            }
        if (past + 1 >= starts.size()) return false;
        for (size_t i = starts[(size_t)past]; i < starts[(size_t)past + 1]; i++) {
            const Inst &inst = m.body[i];
            if (inst.code != 16) continue;
            for (size_t k = 0; k < inst.args.size() && k < inst.extra.size(); k++) // 有一个值是从里面带出来的
                if (inside.count(inst.extra[k])) return false;
        }
        if (!write) return true; // 过了也不写：看不看都一样

        // 要写的数，64 位的拿它的高 32 位：高半截左移 32，再或上低半截
        unsigned top = write->args[6], mine = look->args[left ? 1 : 0];
        const Type *whole = m.type(m.type_of(top)), *half = m.type(m.type_of(mine));
        if (!whole || !half || whole->kind != TypeKind::Int || half->kind != TypeKind::Int) return false;
        if (whole->bits == half->bits) {
            if (part->extra[0]) return false;
        } else {
            if (whole->bits != 64 || half->bits != 32 || part->extra[0] != 1) return false;
            const auto widened = [&](unsigned value) { // 从 32 位补 0 来的：答原来那个
                const Inst *from = made(value);
                const Type *was = from && from->code == 3 && from->opcode == 1 ? m.type(m.type_of(from->args[0])) : nullptr;
                return was && was->kind == TypeKind::Int && was->bits <= 32 ? from->args[0] : NONE;
            };
            const Inst *both = made(top);
            if (!both || both->code != 2 || both->opcode != 11) return false;
            top = NONE;
            for (int i = 0; i < 2 && top == NONE; i++) {
                const Inst *up = made(both->args[i]);
                if (up && up->code == 2 && up->opcode == 7 && m.constant(up->args[1]) && int_constant(up->args[1]) == 32 && widened(both->args[1 - i]) != NONE)
                    top = widened(up->args[0]);
            }
            const Type *was = top == NONE ? nullptr : m.type(m.type_of(top));
            if (!was || was->bits != 32) return false;
        }
        // 是不是同一个数：两边都只许换类型不换位。无符号取大的，写之前再夹到 0 到 1 也行：浮点的位当无符号数看，夹过的只会更小（负的、NaN 夹成 0）
        std::set<unsigned> same = { mine };
        for (const Inst *from = made(mine); from && from->code == 3 && from->opcode == 11; from = made(from->args[0])) same.insert(from->args[0]);
        while (!same.count(top)) {
            const Inst *from = made(top);
            if (!from) return false;
            if (from->code == 3 && from->opcode == 11) top = from->args[0];
            else if (kind == 7 && from->code == 34 && from->args.size() == 2 && int_constant(from->args[0]) == 7) top = from->args[1]; // Saturate
            else return false;
        }
        return true;
    }
    std::string spot(const Resource &r, const Inst &inst, size_t first, size_t count)
    {
        std::string at = resource_name(r);
        for (size_t i = first; i < first + count && i < inst.args.size() && !is_undef(inst.args[i]); i++) at += " " + std::to_string(inst.args[i]);
        return at;
    }
    bool is_undef(unsigned value)
    {
        const Constant *c = m.constant(value);
        return c && c->kind == Constant::Undef;
    }

    void dx_op(const Inst &inst, const std::string &fn)
    {
        uint64_t opcode = inst.args.empty() ? NONE : int_constant(inst.args[0]);
        if (opcode == NONE) {
            missing("dx.op 的操作码不是常量");
            return;
        }
        unsigned op = (unsigned)opcode;
        if (inst.value != NONE) made_by_op[inst.value] = op;
        auto arg_int = [&](size_t i) -> uint64_t { return i < inst.args.size() ? int_constant(inst.args[i]) : NONE; };
        std::string v = inst.value != NONE ? name(inst.value) : std::string();
        if (op == 78) { // AtomicBinOp，见 Shader::commutes
            const uint64_t kind = arg_int(2);
            const unsigned one = kind < 8 && !used(inst.value) ? (unsigned)kind + 1 : 0;
            s.commutes = s.writes && s.commutes != one ? 0 : one;
            s.writes = true;
            if (const Resource *r = handle(inst.args[1])) puts.emplace_back(&inst, spot(*r, inst, 3, 3));
        } else if (fn.find("Store") != std::string::npos || fn.find("Exchange") != std::string::npos || fn.find("Counter") != std::string::npos ||
                   fn.find("write") != std::string::npos) {
            s.commutes = 0;
            s.writes = true;
        } else if (op == 66 || op == 68 || op == 139) { // TextureLoad、BufferLoad、RawBufferLoad
            const Resource *r = handle(inst.args[1]);
            if (r && r->cls == CLASS_UAV) {
                const bool rest = r->buffer && pulled.count(inst.value) && (pulled[inst.value] & ~1u) != 0; // 原始、结构缓冲：后面几个分量是别的格子
                peeks.emplace_back(inst.value, rest ? "别处" : op == 66 ? spot(*r, inst, 3, 3) : spot(*r, inst, 2, 2));
            }
        }
        switch (op) {
        case 4: { // LoadInput(inputSigId, rowIndex, colIndex, gsVertexAxis)
            const Element *e = element(s.inputs, arg_int(1));
            uint64_t row = arg_int(2), column = arg_int(3);
            if (e && s.stage == STAGE_VERTEX && (e->system_value == 1 || e->system_value == 2)) {
                // SV_VertexID 不算 StartVertexLocation、BaseVertexLocation，SV_InstanceID 不算 StartInstanceLocation（真 Windows 答的，探针 ids_*）；Metal 的都算，要减掉
                if (e->system_value == 1) vertex_id = true;
                else instance_id = true;
                body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(" +
                        (e->system_value == 1 ? std::string("vid - base_vid") : std::string("iid - base_iid")) + ");\n";
                return;
            }
            if (e && s.stage == STAGE_PIXEL && (e->system_value == 6 || e->system_value == 7)) {
                missing("像素着色器读剪裁、剔除距离");
                return;
            }
            if (e && s.stage == STAGE_PIXEL && parameter_input(*e)) {
                // 正反面、第几个采样、图元号、覆盖掩码：Metal 里是函数参数。正反面按 D3D 是全 1 或 0
                std::string t = type_name(inst.type), from;
                switch (e->system_value) {
                case 13: front_facing = true; from = t == "bool" ? "front" : "as_type<" + t + ">(front ? 0xffffffffu : 0u)"; break;
                case 12: sample_id = true; from = "as_type<" + t + ">(sample)"; break;
                case 10: primitive_id = true; from = "as_type<" + t + ">(primitive)"; break;
                case 4: target_layer = true; from = "as_type<" + t + ">(layer)"; break;       // 渲染目标数组的第几层（前面几何着色器给的）
                case 5: viewport_index = true; from = "as_type<" + t + ">(viewport)"; break; // 第几个视口
                default: input_coverage = true; from = "as_type<" + t + ">(coverage)"; break;
                }
                body += "    " + t + " " + v + " = " + from + ";\n";
                return;
            }
            if (!e || (row != NONE && row >= e->rows) || (column != NONE && column > 3)) {
                missing("LoadInput 的行号或列号超出这一项");
                return;
            }
            std::string col = column != NONE ? std::to_string(column) : word(inst.args[3]);
            // 几何着色器的输入是一个图元的几个顶点：第 4 个参数是第几个顶点
            std::string where = s.stage == STAGE_GEOMETRY ? "vin[" + word(inst.args[4]) + "]." : "in.";
            std::string from = row_pick("i", *e, row, name(inst.args[2]), where.c_str()) + "[" + col + "]";
            // 像素着色器读的位置：第 4 个分量 D3D 是裁剪空间的 w，Metal 是它的倒数（探针 posw_*）
            if (s.stage == STAGE_PIXEL && e->system_value == 3 && column == 3) from = inst.exact ? exact(3, "float", "1.0f", from) : "1.0f / " + from;
            else if (s.stage == STAGE_PIXEL && e->system_value == 3 && column == NONE) from = "(" + col + " == 3u ? 1.0f / " + from + " : " + from + ")";
            body += "    " + type_name(inst.type) + " " + name(inst.value) + " = " + from + ";\n";
            return;
        }
        case 5: { // StoreOutput(outputSigId, rowIndex, colIndex, value)
            const Element *e = element(s.outputs, arg_int(1));
            uint64_t row = arg_int(2), column = arg_int(3);
            if (!e || (row != NONE && row >= e->rows) || (column != NONE && column > 3) || (scalar_output(*e) && (row != 0 || column != 0))) {
                missing("StoreOutput 的行号或列号超出这一项");
                return;
            }
            if (ignored_output(*e)) return;
            std::string value = name(inst.args[4]);
            if (e->system_value == 4 || e->system_value == 5 || e->system_value == 14) value = "as_type<uint>(" + value + ")";
            if (scalar_output(*e)) {
                body += "    out." + field("o", e->id) + " = " + value + ";\n";
                return;
            }
            std::string col = "[" + (column != NONE ? std::to_string(column) : word(inst.args[3])) + "]";
            if (row != NONE) {
                body += "    out." + row_field("o", *e, row) + col + " = " + value + ";\n";
                return;
            }
            for (unsigned k = 0; k < e->rows; k++)
                body += std::string(k ? "    else if" : "    if") + " (" + word(inst.args[2]) + " == " + std::to_string(k) + "u) out." +
                        row_field("o", *e, k) + col + " = " + value + ";\n";
            return;
        }
        case 97:   // EmitStream(streamId)：出一个顶点（这时 out 里的值）
        case 98:   // CutStream(streamId)：结束当前的条带
        case 99: { // EmitThenCutStream(streamId)
            if (s.stage != STAGE_GEOMETRY || !s.as_function) {
                missing("几何着色器以外的 EmitStream、CutStream");
                return;
            }
            if (arg_int(1) != 0) missing("几何着色器往第 0 路以外的流输出");
            if (op != 98) body += "    keainie_emit(em, out);\n";
            if (op != 97) body += "    em.strip = 0;\n";
            return;
        }
        case 100: // GSInstanceID()：[instance(n)] 里这是第几遍
            if (s.stage != STAGE_GEOMETRY) missing("几何着色器以外的 GSInstanceID");
            body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(gsi);\n";
            return;
        case 108: // PrimitiveID()：几何着色器读这一回的输入图元是第几个
            if (s.stage != STAGE_GEOMETRY) missing("几何着色器以外的 PrimitiveID");
            body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(primitive);\n";
            return;
        case 57: { // CreateHandle(resourceClass, rangeId, index, nonUniformIndex)
            uint64_t cls = arg_int(1), id = arg_int(2), index = arg_int(3);
            for (size_t i = 0; i < s.resources.size(); i++) {
                const Resource &r = s.resources[i];
                if (r.cls != cls || r.id != id) continue;
                if (index != r.lower) missing("资源数组（CreateHandle 的下标不是起始寄存器）");
                handles[inst.value] = (unsigned)i;
                return;
            }
            missing("CreateHandle 找不到资源");
            return;
        }
        case 59: { // CBufferLoadLegacy(handle, regIndex)：读 16 字节的第 regIndex 行
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (fn != "dx.op.cbufferLoadLegacy.f32" && fn != "dx.op.cbufferLoadLegacy.i32") missing(fn);
            uint64_t row = arg_int(2);
            body += "    uint4 " + v + " = " + resource_name(*r) + "[" + (row != NONE ? std::to_string((uint32_t)row) + "u" : word(inst.args[2])) + "];\n";
            aggregates[inst.value] = { v, "uint", "", "", {} };
            return;
        }
        case 60:   // Sample(srv, sampler, coord0..3, offset0..2, clamp)
        case 61:   // SampleBias(srv, sampler, coord0..3, offset0..2, bias, clamp)
        case 62: { // SampleLevel(srv, sampler, coord0..3, offset0..2, LOD)
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            if (op == 60 && !is_undef(inst.args[10])) missing("Sample 带最小细节层夹值");
            if (op == 61 && !is_undef(inst.args[11])) missing("SampleBias 带最小细节层夹值");
            unsigned dims = r->shape == 1 || r->shape == 6 ? 1 : r->shape == 4 ? 3 : 2;
            std::string extra = (layer.empty() ? "" : ", " + layer) + (op == 62 ? ", level(" + name(inst.args[10]) + ")" : op == 61 ? ", bias(" + name(inst.args[10]) + ")" : "");
            if (r->shape != 5 && r->shape != 9) extra += offsets(inst, 7, dims);
            std::string elem = component(r->element);
            body += "    " + elem + "4 " + v + " = " + texel4(*r, resource_name(*r) + ".sample(" + resource_name(*smp) + ", " + coord + extra + ")") + ";\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 65: { // SampleCmpLevelZero(srv, sampler, coord0..3, offset0..2, compareValue)：拿纹素和比较值比，答 0 或 1，线性过滤时按权重混
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            if (r->shape != 2 && r->shape != 7 && r->shape != 5 && r->shape != 9) {
                missing("这种纹理的比较采样（形状 " + std::to_string(r->shape) + "）");
                return;
            }
            if (!r->heap.empty()) {
                missing("从描述符堆里取的纹理做比较采样");
                return;
            }
            if (!r->depth) { // 先记下，整个着色器按深度纹理重翻一遍（见 translate）
                want_depth.insert((unsigned)(r - s.resources.data()));
                body += "    float4 " + v + " = float4(0);\n";
                aggregates[inst.value] = { v, "float", "", "", {} };
                return;
            }
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            // SampleCmp（64，自己算细节层）还没有真 Windows 的题，先不做
            std::string extra = (layer.empty() ? "" : ", " + layer) + ", " + name(inst.args[10]) + ", level(0)";
            if (r->shape != 5 && r->shape != 9) extra += offsets(inst, 7, 2);
            body += "    float4 " + v + " = float4(" + resource_name(*r) + ".sample_compare(" + resource_name(*smp) + ", " + coord + extra + "));\n";
            aggregates[inst.value] = { v, "float", "", "", {} };
            return;
        }
        case 63: { // SampleGrad(srv, sampler, coord0..3, offset0..2, ddx0..2, ddy0..2, clamp)
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            if (!is_undef(inst.args[16])) missing("SampleGrad 带最小细节层夹值");
            unsigned dims = r->shape == 1 || r->shape == 6 ? 1 : r->shape == 4 || r->shape == 5 || r->shape == 9 ? 3 : 2;
            auto vec = [&](size_t first) {
                std::string list;
                for (unsigned k = 0; k < dims; k++) list += (k ? ", " : "") + name(inst.args[first + k]);
                return "float" + std::to_string(std::max(dims, 2u)) + "(" + list + (dims == 1 ? ", 0.0f)" : ")");
            };
            std::string kind = r->shape == 5 || r->shape == 9 ? "gradientcube" : dims == 3 ? "gradient3d" : "gradient2d";
            std::string extra = (layer.empty() ? "" : ", " + layer) + ", " + kind + "(" + vec(10) + ", " + vec(13) + ")";
            if (r->shape != 5 && r->shape != 9) extra += offsets(inst, 7, dims);
            std::string elem = component(r->element);
            body += "    " + elem + "4 " + v + " = " + texel4(*r, resource_name(*r) + ".sample(" + resource_name(*smp) + ", " + coord + extra + ")") + ";\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 73: { // TextureGather(srv, sampler, coord0..3, offset0, offset1, channel)：双线性那四个纹素的某一个通道
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            if (r->shape != 2 && r->shape != 7 && r->shape != 5 && r->shape != 9) {
                missing("这种纹理的 Gather（形状 " + std::to_string(r->shape) + "）");
                return;
            }
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            uint64_t channel = arg_int(9);
            if (channel > 3) {
                missing("Gather 的通道不是常量");
                return;
            }
            std::string extra = layer.empty() ? "" : ", " + layer;
            if (r->shape != 5 && r->shape != 9) { // 立方体的没有偏移；Metal 的偏移在通道前面，要写全
                std::string o = offsets(inst, 7, 2);
                extra += o.empty() ? ", int2(0)" : o;
            }
            if (r->depth && channel != 0) {
                missing("深度纹理 Gather 红以外的通道");
                return;
            }
            if (!r->depth) extra += std::string(", component::") + "xyzw"[channel];
            std::string elem = component(r->element);
            body += "    " + elem + "4 " + v + " = " + resource_name(*r) + ".gather(" + resource_name(*smp) + ", " + coord + extra + ");\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 72: { // GetDimensions(handle, mip)：{宽, 高, 深或层数, mip 级数}；类型缓冲答元素个数
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            std::string n = resource_name(*r), mip = is_undef(inst.args[2]) || r->cls == CLASS_UAV ? "" : word(inst.args[2]);
            std::string x, y = "0u", z = "0u", w = "0u";
            bool levels = r->cls != CLASS_UAV;
            switch (r->shape) {
            case 10: x = n + ".get_width() - " + typed_shift(*r); break;
            case 1: x = n + ".get_width(" + mip + ")"; break;
            case 6: x = n + ".get_width(" + mip + ")", y = n + ".get_array_size()"; break;
            case 2: case 5: x = n + ".get_width(" + mip + ")", y = n + ".get_height(" + mip + ")"; break;
            case 7: case 9: x = n + ".get_width(" + mip + ")", y = n + ".get_height(" + mip + ")", z = n + ".get_array_size()"; break;
            case 4: x = n + ".get_width(" + mip + ")", y = n + ".get_height(" + mip + ")", z = n + ".get_depth(" + mip + ")"; break;
            case 3: case 8: // 多重采样：第四个答采样数（DXIL 说明的 GetDimensions 表）
                x = n + ".get_width()", y = n + ".get_height()", w = n + ".get_num_samples()", levels = false;
                if (r->shape == 8) z = n + ".get_array_size()";
                break;
            case 11: case 12: { // 原始缓冲答字节数，结构缓冲答几项：视图的字节数绑的时候给（DXIL 说明的 GetDimensions 表）
                if (!r->buffer || (r->shape == 12 && !r->stride)) {
                    missing("这种缓冲的 GetDimensions");
                    return;
                }
                std::string bytes = buffer_bytes(*r);
                x = r->shape == 11 ? bytes : bytes + " / " + std::to_string(r->stride) + "u";
                levels = false;
                break;
            }
            default: missing("这种资源的 GetDimensions（形状 " + std::to_string(r->shape) + "）"); return;
            }
            if (levels && r->shape != 10) w = n + ".get_num_mip_levels()";
            body += "    uint4 " + v + " = uint4(" + x + ", " + y + ", " + z + ", " + w + ");\n";
            aggregates[inst.value] = { v, "uint", "", "", {} };
            return;
        }
        case 66: { // TextureLoad(srv, mipLevelOrSampleCount, coord0..2, offset0..2)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, true, coord, layer)) return;
            // 带偏移：加到整数坐标上（D3D 的 Load 偏移是纹素数）
            unsigned dims = r->shape == 1 || r->shape == 6 ? 1 : r->shape == 4 ? 3 : 2;
            bool shifted = false;
            std::string parts;
            for (unsigned i = 0; i < dims; i++) {
                std::string c = word(inst.args[3 + i]);
                if (!is_undef(inst.args[6 + i]) && int_constant(inst.args[6 + i]) != 0) c += " + " + word(inst.args[6 + i]), shifted = true;
                parts += (i ? ", " : "") + c;
            }
            if (shifted) coord = "uint" + std::to_string(std::max(dims, 2u)) + "(" + parts + (dims == 1 ? ", 0u)" : ")");
            // 第二个参数：多重采样的是第几个采样，别的是 mip 级
            std::string mip = is_undef(inst.args[2]) ? "" : ", " + word(inst.args[2]);
            std::string elem = component(r->element), read = texel4(*r, resource_name(*r) + ".read(" + coord + (layer.empty() ? "" : ", " + layer) + mip + ")");
            if (maybe_wide(*r)) read = "KREAD_" + resource_name(*r) + "(" + read + ")";
            body += "    " + elem + "4 " + v + " = " + read + ";\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 68:   // BufferLoad(srv, index, wot)
        case 69: { // BufferStore(uav, coord0, coord1, value0..3, mask)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (r->shape == 10) { // 类型缓冲：第几个元素（加上视图凑整多出来的），照描述符的格式转成四个分量
                std::string elem = component(r->element),
                            index = "(" + word(inst.args[2]) + " + " + typed_shift(*r) + ")";
                if (op == 68) {
                    body += "    " + elem + "4 " + v + " = " + resource_name(*r) + ".read(" + index + ");\n";
                    aggregates[inst.value] = { v, elem, "", "", {} };
                    return;
                }
                std::string value_type = type_name(m.type_of(inst.args[4])), parts;
                for (unsigned k = 0; k < 4; k++) {
                    std::string x = name(inst.args[4 + k]);
                    if (is_undef(inst.args[4 + k])) x = elem + "(0)";
                    else if (value_type != elem) x = "as_type<" + elem + ">(" + x + ")";
                    parts += std::string(k ? ", " : "") + x;
                }
                body += "    " + resource_name(*r) + ".write(" + elem + "4(" + parts + "), " + index + ");\n";
                return;
            }
            if (!r->buffer || r->cls == CLASS_CBV) {
                missing("这种资源的 BufferLoad、BufferStore");
                return;
            }
            // 结构缓冲：第几项乘一项的字节数加项内偏移；原始缓冲：直接是字节偏移。缓冲在 Metal 里按 4 字节一格
            std::string base = r->shape == 12
                                   ? "((" + word(inst.args[2]) + " * " + std::to_string(r->stride) + "u + " + word(inst.args[3]) + ") >> 2)"
                                   : "(" + word(inst.args[2]) + " >> 2)";
            if (op == 68) {
                if (fn != "dx.op.bufferLoad.f32" && fn != "dx.op.bufferLoad.i32") missing(fn);
                buffer_load(inst.value, *r, base, 1);
                return;
            }
            if (fn != "dx.op.bufferStore.f32" && fn != "dx.op.bufferStore.i32") missing(fn);
            uint64_t mask = arg_int(8);
            if (mask == NONE) {
                missing("BufferStore 的写哪几个不是常量");
                return;
            }
            std::string at = "a" + std::to_string(inst.args[1]) + "_" + std::to_string(body.size());
            body += "    uint " + at + " = " + base + ";\n";
            buffer_store(*r, at, inst, 4, mask);
            return;
        }
        case 93:   // ThreadId(component)
        case 94:   // GroupId(component)
        case 95: { // ThreadIdInGroup(component)
            uint64_t c = arg_int(1);
            if (c > 2) {
                missing("线程号的分量不是常量");
                return;
            }
            const char *source = op == 93 ? "tid" : op == 94 ? "gid" : "ltid";
            (op == 93 ? thread_id : op == 94 ? group_id : local_id) = true;
            body += "    int " + v + " = as_type<int>(" + source + "[" + std::to_string(c) + "]);\n";
            return;
        }
        case 96: // FlattenedThreadIdInGroup()
            local_index = true;
            body += "    int " + v + " = as_type<int>(lidx);\n";
            return;
        case 217: { // CreateHandleFromBinding(bind {起始, 结束, 空间, 类}, index, nonUniformIndex)（着色器模型 6.6）
            const Constant *bind = m.constant(inst.args[1]);
            uint64_t field[4] = { 0, 0, 0, 0 };
            if (!bind || (bind->kind != Constant::Null && (bind->kind != Constant::Aggregate || bind->elems.size() < 4))) {
                missing("CreateHandleFromBinding 的绑定不是常量");
                return;
            }
            if (bind->kind == Constant::Aggregate)
                for (unsigned k = 0; k < 4; k++) field[k] = int_constant((unsigned)bind->elems[k]);
            uint64_t index = arg_int(2);
            for (size_t i = 0; i < s.resources.size(); i++) {
                const Resource &r = s.resources[i];
                if (r.cls != field[3] || r.space != field[2] || r.lower != field[0]) continue;
                if (index != r.lower) missing("资源数组（CreateHandleFromBinding 的下标不是起始寄存器）");
                handles[inst.value] = (unsigned)i;
                return;
            }
            missing("CreateHandleFromBinding 找不到资源");
            return;
        }
        case 218: { // CreateHandleFromHeap(index, samplerHeap, nonUniformIndex)：从描述符堆里按下标取（着色器模型 6.6）；样子由后面的 AnnotateHandle 给
            uint64_t samplers = arg_int(2); // i1 的真存成 -1
            if (samplers == NONE) {
                missing("CreateHandleFromHeap 的堆不是常量");
                return;
            }
            heap_index[inst.value] = { word(inst.args[1]), samplers != 0 };
            return;
        }
        case 216: { // AnnotateHandle(res, props)：给句柄加上资源的样子，资源还是那一个
            auto from_heap = heap_index.find(inst.args[1]);
            if (from_heap != heap_index.end()) {
                // 资源的样子（真 Windows 的 dxc 编出来的对照着读）：第一个数低 8 位是形状、第 12 位是可读写、第 15 位是比较采样器；
                // 第二个数：纹理、类型缓冲是分量类型 | 分量个数 << 8，结构缓冲是一项几个字节，常量缓冲是总字节数
                const Constant *props = m.constant(inst.args[2]);
                if (!props || props->kind != Constant::Aggregate || props->elems.size() < 2) {
                    missing("AnnotateHandle 的资源样子不是常量");
                    return;
                }
                uint64_t w0 = int_constant((unsigned)props->elems[0]), w1 = int_constant((unsigned)props->elems[1]);
                Resource r;
                r.shape = (unsigned)(w0 & 0xff);
                r.cls = r.shape == 13 ? CLASS_CBV : r.shape == 14 ? CLASS_SAMPLER : (w0 & 0x1000) ? CLASS_UAV : CLASS_SRV;
                r.buffer = r.shape == 11 || r.shape == 12 || r.shape == 13;
                if (r.shape == 12) r.stride = (unsigned)w1;
                else if (r.shape == 13) r.stride = (unsigned)w1;
                else if (r.shape != 11 && r.shape != 14) r.element = (unsigned)(w1 & 0xff);
                r.id = 1000 + (unsigned)heap_resources.size();
                if (s.stage == STAGE_VERTEX) {
                    missing("顶点着色器里的无绑定资源");
                    return;
                }
                if (from_heap->second.second != (r.cls == CLASS_SAMPLER)) {
                    missing("从采样器堆里取的不是采样器（或者反过来）");
                    return;
                }
                std::string member;
                if (r.cls == CLASS_SAMPLER) member = "sampler s";
                else if (r.cls == CLASS_CBV) member = "constant uint4 *p";
                else if (r.buffer) member = r.cls == CLASS_UAV ? "device uint *p" : "constant uint *p";
                else {
                    r.heap = "?"; // 堆里的：同一种视角几处共用，可读写的一律按可读写声明（不判断只写）
                    std::string declared = resource_parameter(r); // 「纹理类型 名字 [[texture(槽)]]」：只要类型
                    member = declared.substr(0, declared.find('>') + 1) + " t";
                }
                std::string view = heap_view(member, r.cls == CLASS_SAMPLER);
                r.heap = view + "[" + from_heap->second.first + "]";
                heap_handles[inst.value] = (unsigned)heap_resources.size();
                heap_resources.push_back(r);
                return;
            }
            auto at = handles.find(inst.args[1]);
            if (at == handles.end()) {
                missing("AnnotateHandle 的句柄不是建出来的");
                return;
            }
            handles[inst.value] = at->second;
            return;
        }
        case 6: case 7: case 12: case 13: case 14: case 15: case 16: case 17: case 18: case 19: case 20:
        case 21: case 22: case 23: case 24: case 25: case 26: case 27: case 28: case 29: { // 一元浮点
            static const std::map<unsigned, const char *> fns = {
                { 6, "fabs" }, { 7, "saturate" }, { 12, "cos" }, { 13, "sin" }, { 14, "tan" }, { 15, "acos" }, { 16, "asin" }, { 17, "atan" },
                { 18, "cosh" }, { 19, "sinh" }, { 20, "tanh" }, { 21, "exp2" }, { 22, "fract" }, { 23, "log2" }, { 24, "sqrt" }, { 25, "rsqrt" },
                { 26, "rint" }, { 27, "floor" }, { 28, "ceil" }, { 29, "trunc" },
            };
            std::string t = type_name(inst.type), a = name(inst.args[1]);
            define_real(inst, t, inst.exact && op == 7 && scalar_real(t) ? helper("saturate", t) + "(" + a + ")" : std::string(fns.at(op)) + "(" + a + ")");
            return;
        }
        case 8: case 9: case 10: case 11: { // IsNaN、IsInf、IsFinite、IsNormal：按位判断（Metal 默认开快速数学，isnan 这类会被当成永远假）
            const Type *t = m.type(m.type_of(inst.args[1]));
            bool half = t && t->kind == TypeKind::Half;
            std::string x = name(inst.args[1]), bits = half ? "(as_type<ushort>(" + x + ") & 0x7fffu)" : "(as_type<uint>(" + x + ") & 0x7fffffffu)";
            std::string inf = half ? "0x7c00u" : "0x7f800000u", low = half ? "0x0400u" : "0x00800000u", result;
            if (op == 8) result = bits + " > " + inf;
            else if (op == 9) result = bits + " == " + inf;
            else if (op == 10) result = bits + " < " + inf;
            else result = "(" + bits + " >= " + low + " && " + bits + " < " + inf + ")";
            define(inst.value, "bool", result);
            return;
        }
        case 35: case 36: { // FMax、FMin：有一个是 NaN 答另一个（Metal 的 fmax、fmin 一样，可快速数学下编译器当 NaN 不存在）
            std::string t = type_name(inst.type);
            define_real(inst, t, (inst.exact && scalar_real(t) ? helper(op == 35 ? "max" : "min", t) : op == 35 ? "fmax" : "fmin") + "(" + name(inst.args[1]) + ", " + name(inst.args[2]) + ")");
            return;
        }
        case 37: case 38: // IMax、IMin
            define(inst.value, type_name(inst.type), (op == 37 ? "max(" : "min(") + name(inst.args[1]) + ", " + name(inst.args[2]) + ")");
            return;
        case 39: case 40: { // UMax、UMin：按无符号比
            std::string t = type_name(inst.type), u = "as_type<u" + t + ">(";
            define(inst.value, t, "as_type<" + t + ">(" + (op == 39 ? "max(" : "min(") + u + name(inst.args[1]) + "), " + u + name(inst.args[2]) + ")))");
            return;
        }
        case 46: // FMad(a, b, c) = a * b + c
            if (inst.exact) {
                std::string t = type_name(inst.type);
                define_real(inst, t, exact(5, t, name(inst.args[1]), name(inst.args[2]), name(inst.args[3])));
                return;
            }
            define_real(inst, type_name(inst.type), name(inst.args[1]) + " * " + name(inst.args[2]) + " + " + name(inst.args[3]));
            return;
        case 48: case 49: { // IMad、UMad：回绕
            std::string t = type_name(inst.type), u = "as_type<u" + t + ">(";
            define(inst.value, t, "as_type<" + t + ">(" + u + name(inst.args[1]) + ") * " + u + name(inst.args[2]) + ") + " + u + name(inst.args[3]) + "))");
            return;
        }
        case 54: case 55: case 56: { // Dot2、Dot3、Dot4(a 的各分量, b 的各分量)
            unsigned n = op - 52;
            std::string sum;
            if (inst.exact) {
                std::string t = type_name(inst.type);
                for (unsigned k = 0; k < n; k++) {
                    std::string one = exact(2, t, name(inst.args[1 + k]), name(inst.args[1 + n + k]));
                    sum = k ? exact(0, t, sum, one) : one;
                }
            } else
                for (unsigned k = 0; k < n; k++) sum += (k ? " + " : "") + name(inst.args[1 + k]) + " * " + name(inst.args[1 + n + k]);
            {
                bool hard = inst.exact || !strict; // 并进来的算式里有要求精确的，整句按精确算
                for (unsigned a : inst.args) hard = hard || tight.count(a);
                body += "    " + type_name(inst.type) + " " + v + " = " + sum + ";" + (hard ? "" : std::string(1, LOOSE)) + "\n";
            }
            return;
        }
        case 80: { // Barrier(mode)：1 同步一组线程，2 全局 UAV 栅栏，4 组内 UAV 栅栏，8 组内共享内存栅栏
            uint64_t mode = arg_int(1);
            if (mode == NONE) {
                missing("Barrier 的方式不是常量");
                return;
            }
            std::string flags;
            if (mode & 8) flags += "mem_flags::mem_threadgroup";
            if (mode & 6) flags += std::string(flags.empty() ? "" : " | ") + "mem_flags::mem_device | mem_flags::mem_texture";
            if (!(mode & 1)) { // 只要栅栏、不等别的线程：Metal 的 atomic_thread_fence，范围按最大的那种
                if (!flags.empty()) {
                    body += "    atomic_thread_fence(" + flags + ", memory_order_seq_cst, " + (mode & 2 ? "thread_scope_device" : "thread_scope_threadgroup") + ");\n";
                    s.msl_version = std::max(s.msl_version, 32u); // 这种写法 3.2 起才有
                }
                return;
            }
            body += "    threadgroup_barrier(" + (flags.empty() ? std::string("mem_flags::mem_none") : flags) + ");\n";
            return;
        }
        case 130: // LegacyF32ToF16(value)：低 16 位是半精度
            // 向 0 舍，放不下的大数是 65504（探针 math_half_*）；Metal 的转换舍到最近、放不下是无穷，绝对值变大了就退一格
            half_bits = true;
            body += "    int " + v + " = keainie_half_bits(" + name(inst.args[1]) + ");\n";
            return;
        case 131: { // LegacyF16ToF32(value)：取低 16 位当半精度。无穷和 NaN 照位拼（硬件转换会把发信号的 NaN 改成安静的，真 Windows 保留原样）
            // 看不到 NaN 的位的（接着就拿去算、去比）直接让硬件换，小程序里量过快一倍多
            const Value &from = m.values[inst.args[1]];
            const Inst *shift = from.kind == Value::Instruction ? &m.body[from.index] : nullptr;
            bool high = shift && shift->code == 2 && shift->opcode == 8 && int_constant(shift->args[1]) == 16; // 右移 16 位再取低 16 位：就是高的那一半
            std::string half = "as_type<half2>(" + name(high ? shift->args[0] : inst.args[1]) + ")" + (high ? ".y" : ".x");
            if (nan_hidden(inst.value)) define(inst.value, "float", "float(" + half + ")");
            else {
                half_values = true;
                body += "    float " + v + " = keainie_half_value(" + half + ");\n";
            }
            return;
        }
        case 163: case 164: { // Dot4AddI8Packed、Dot4AddU8Packed(acc, a, b)：四个 8 位相乘加到 acc 上
            std::string vec = op == 163 ? "char4" : "uchar4", a = "as_type<" + vec + ">(" + name(inst.args[2]) + ")", b = "as_type<" + vec + ">(" + name(inst.args[3]) + ")";
            std::string sum;
            for (const char *c : { "x", "y", "z", "w" }) sum += std::string(sum.empty() ? "" : " + ") + "int(" + a + "." + c + ") * int(" + b + "." + c + ")";
            body += "    int " + v + " = as_type<int>(" + word(inst.args[1]) + " + as_type<uint>(" + sum + "));\n";
            return;
        }
        case 219: { // Unpack4x8(mode, packed)：0 按无符号、1 按有符号展开成 4 个
            uint64_t mode = arg_int(1);
            bool wide = fn.find(".i16") == std::string::npos;
            std::string t = wide ? "int4" : "short4";
            body += "    " + t + " " + v + " = " + t + "(" + (mode == 1 ? "as_type<char4>(" : "as_type<uchar4>(") + name(inst.args[2]) + "));\n";
            aggregates[inst.value] = { v, wide ? "int" : "short", "", "", {} };
            return;
        }
        case 220: { // Pack4x8(mode, x, y, z, w)：0 截断，1 夹到 0..255，2 夹到 -128..127
            uint64_t mode = arg_int(1);
            if (mode > 2) {
                missing("Pack4x8 的方式不是常量");
                return;
            }
            std::string parts;
            for (unsigned k = 0; k < 4; k++) {
                std::string x = "int(" + name(inst.args[2 + k]) + ")";
                if (mode == 1) x = "clamp(" + x + ", 0, 255)";
                if (mode == 2) x = "clamp(" + x + ", -128, 127)";
                parts += std::string(k ? ", " : "") + "uchar(" + x + ")";
            }
            body += "    int " + v + " = as_type<int>(uchar4(" + parts + "));\n";
            return;
        }
        case 139: case 140: { // RawBufferLoad(srv, index, elementOffset, mask, alignment)、RawBufferStore(uav, index, elementOffset, v0..3, mask, alignment)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (!r->buffer || r->cls == CLASS_CBV) {
                missing("RawBuffer 读写的不是缓冲");
                return;
            }
            if (fn.find(".f16") != std::string::npos || fn.find(".i16") != std::string::npos) {
                missing(fn);
                return;
            }
            unsigned words = fn.find(".i64") != std::string::npos || fn.find(".f64") != std::string::npos ? 2 : 1; // 64 位：一个分量两个字，低位在前
            std::string offset = is_undef(inst.args[3]) ? std::string("0u") : word(inst.args[3]);
            std::string base = r->shape == 12 ? "((" + word(inst.args[2]) + " * " + std::to_string(r->stride) + "u + " + offset + ") >> 2)"
                                              : "(" + word(inst.args[2]) + " >> 2)";
            if (op == 139) {
                buffer_load(inst.value, *r, base, words);
                return;
            }
            uint64_t mask = arg_int(8);
            if (mask == NONE) {
                missing("RawBufferStore 的写哪几个不是常量");
                return;
            }
            std::string at = "a" + std::to_string(inst.args[1]) + "_" + std::to_string(body.size());
            body += "    uint " + at + " = " + base + ";\n";
            if (words == 1) buffer_store(*r, at, inst, 4, mask);
            else
                for (unsigned k = 0; k < 4; k++)
                    if (mask & (1u << k))
                        body += "    *(device packed_uint2 *)&" + resource_name(*r) + "[" + at + " + " + std::to_string(2 * k) + "] = packed_uint2(as_type<uint2>(" + name(inst.args[4 + k]) + "));\n";
            return;
        }
        case 67: { // TextureStore(uav, c0, c1, c2, v0..3, mask)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (r->buffer) {
                missing("类型缓冲（RWBuffer<T>）的写");
                return;
            }
            std::string coord, layer;
            if (!coordinates(*r, inst, 2, true, coord, layer)) return;
            std::string elem = component(r->element), value_type = type_name(m.type_of(inst.args[5])), parts;
            for (unsigned k = 0; k < 4; k++) {
                std::string x = name(inst.args[5 + k]);
                if (is_undef(inst.args[5 + k])) x = elem + "(0)";
                else if (value_type != elem) x = "as_type<" + elem + ">(" + x + ")";
                parts += std::string(k ? ", " : "") + x;
            }
            std::string value = elem + "4(" + parts + ")";
            if (maybe_wide(*r)) value = "KWRITE_" + resource_name(*r) + "(" + value + ")";
            body += "    " + resource_name(*r) + ".write(" + value + ", " + coord + (layer.empty() ? "" : ", " + layer) + ");\n";
            return;
        }
        case 82: // Discard(condition)
            body += "    if (" + name(inst.args[1]) + ") discard_fragment();\n";
            return;
        case 83: case 84: case 85: case 86: { // DerivCoarseX/Y、DerivFineX/Y：Metal 的 dfdx、dfdy 不分粗细
            std::string x = name(inst.args[1]);
            if (s.stage == STAGE_COMPUTE) {
                // 着色器模型 6.6 的计算着色器也能求导。Metal 的计算函数里不让用 dfdx，拿邻居相减：粗的按这一组左上那个，细的按自己所在的那一对。
                // 线程组是二维的：真 Windows 按线程号 (x, y) 的 2x2 方块分组（探针 loops_deriv 实测）。左右邻居是线程号异或 1，上下邻居差一行的宽，
                // 两行要落在同一个 simd 组里才取得到（Metal 的 simd 组按线程号连着排）。一维的：每 4 个连着的一组，排成 [0 1; 2 3]，和 Metal 的 quad 一样
                lane_index = true;
                std::string from, to;
                unsigned wide = s.threads[0];
                if (s.threads[1] > 1 || s.threads[2] > 1) {
                    if (wide < 2 || wide > 16 || (wide & (wide - 1))) {
                        missing("计算着色器求导：线程组宽 " + std::to_string(wide));
                        return;
                    }
                    std::string l = "uint(lane)", w = std::to_string(wide) + "u", xo = "(" + l + " & 1u)", yo = "((" + l + " / " + w + ") & 1u)";
                    std::string corner = "(" + l + " - " + xo + " - " + yo + " * " + w + ")", left = "(" + l + " - " + xo + ")", top = "(" + l + " - " + yo + " * " + w + ")";
                    if (op == 83) from = corner, to = corner + " + 1u";
                    else if (op == 84) from = corner, to = corner + " + " + w;
                    else if (op == 85) from = left, to = left + " + 1u";
                    else from = top, to = top + " + " + w;
                    body += "    " + type_name(inst.type) + " " + v + " = simd_shuffle(" + x + ", ushort(" + to + ")) - simd_shuffle(" + x + ", ushort(" + from + "));\n";
                    return;
                }
                std::string q = "(uint(lane) & 3u)";
                if (op == 83) from = "0u", to = "1u";
                else if (op == 84) from = "0u", to = "2u";
                else if (op == 85) from = "(" + q + " & 2u)", to = "(" + q + " | 1u)";
                else from = "(" + q + " & 1u)", to = "(" + q + " | 2u)";
                body += "    " + type_name(inst.type) + " " + v + " = quad_shuffle(" + x + ", ushort(" + to + ")) - quad_shuffle(" + x + ", ushort(" + from + "));\n";
                return;
            }
            body += "    " + type_name(inst.type) + " " + v + " = " + (op == 83 || op == 85 ? "dfdx(" : "dfdy(") + x + ");\n";
            return;
        }
        case 30: case 31: case 32: case 33: case 34: { // Bfrev、Countbits、FirstbitLo、FirstbitHi、FirstbitSHi
            std::string t = type_name(inst.type), x = word(inst.args[1]), e;
            if (op == 30) e = "as_type<" + t + ">(reverse_bits(" + x + "))";
            else if (op == 31) e = t + "(popcount(" + x + "))";
            else if (op == 32) e = "(" + x + " == 0u ? " + t + "(-1) : " + t + "(ctz(" + x + ")))";
            // FirstbitHi、FirstbitSHi 从最高位往下数（真 Windows 实测；HLSL 的 firstbithigh 由编译器再拿 31 去减）
            else if (op == 33) e = "(" + x + " == 0u ? " + t + "(-1) : " + t + "(clz(" + x + ")))";
            else // 有符号：负数找第一个 0，正数找第一个 1；0 和 -1 答 -1
                e = "(" + x + " == 0u || " + x + " == 0xffffffffu ? " + t + "(-1) : " + t + "(clz(as_type<int>(" + x + ") < 0 ? ~" + x + " : " + x + ")))";
            body += "    " + t + " " + v + " = " + e + ";\n";
            return;
        }
        case 110: // WaveIsFirstLane
            body += "    bool " + v + " = simd_is_first();\n";
            return;
        case 111: case 112: // WaveGetLaneIndex、WaveGetLaneCount
            if (op == 111) lane_index = true;
            else lane_count = true;
            body += "    int " + v + " = as_type<int>(" + (op == 111 ? "lane" : "lanes") + ");\n";
            return;
        case 113: case 114: // WaveAnyTrue、WaveAllTrue
            body += "    bool " + v + " = " + (op == 113 ? "simd_any(" : "simd_all(") + name(inst.args[1]) + ");\n";
            return;
        case 115: // WaveActiveAllEqual
            body += "    bool " + v + " = simd_all(" + name(inst.args[1]) + " == " + lanes_of(m.type_of(inst.args[1]), "simd_broadcast_first(", name(inst.args[1]), ")") + ");\n";
            return;
        case 116: { // WaveActiveBallot(condition)：四个 32 位，SIMD 组是 32 个线程，后三个是 0
            body += "    uint4 " + v + " = uint4(uint(ulong(simd_ballot(" + name(inst.args[1]) + "))), 0u, 0u, 0u);\n";
            aggregates[inst.value] = { v, "uint", "", "", {} };
            return;
        }
        case 117: // WaveReadLaneAt(value, lane)
            body += "    " + type_name(inst.type) + " " + v + " = " + lanes_of(inst.type, "simd_shuffle(", name(inst.args[1]), ", ushort(" + word(inst.args[2]) + "))") + ";\n";
            return;
        case 118: // WaveReadLaneFirst(value)
            body += "    " + type_name(inst.type) + " " + v + " = " + lanes_of(inst.type, "simd_broadcast_first(", name(inst.args[1]), ")") + ";\n";
            return;
        case 119: case 121: { // WaveActiveOp、WavePrefixOp(value, op, sign)：0 加 1 乘 2 取小 3 取大
            uint64_t kind = arg_int(2), sign = arg_int(3);
            std::string t = type_name(inst.type), x = name(inst.args[1]);
            if (kind == NONE || sign == NONE || (op == 121 && kind > 1)) {
                missing("WaveActiveOp、WavePrefixOp 的做法不是常量");
                return;
            }
            static const char *const active[] = { "simd_sum", "simd_product", "simd_min", "simd_max" };
            std::string fn = op == 121 ? (kind == 0 ? "simd_prefix_exclusive_sum" : "simd_prefix_exclusive_product") : active[kind & 3];
            bool unsigned_ = sign == 1 && t != "float" && t != "half" && (kind == 2 || kind == 3);
            std::string e = unsigned_ ? "as_type<" + t + ">(" + fn + "(as_type<u" + t + ">(" + x + ")))" : fn + "(" + x + ")";
            body += "    " + t + " " + v + " = " + e + ";\n";
            return;
        }
        case 120: { // WaveActiveBit(value, op)：0 与 1 或 2 异或
            uint64_t kind = arg_int(2);
            static const char *const bits[] = { "simd_and", "simd_or", "simd_xor" };
            if (kind > 2) {
                missing("WaveActiveBit 的做法不是常量");
                return;
            }
            body += "    " + type_name(inst.type) + " " + v + " = " + bits[kind] + "(" + name(inst.args[1]) + ");\n";
            return;
        }
        case 78: { // AtomicBinOp(uav, op, offset0..2, value)：答原来的值。0 加 1 与 2 或 3 异或 4 有符号小 5 有符号大 6 无符号小 7 无符号大 8 换
            const Resource *r = handle(inst.args[1]);
            uint64_t kind = arg_int(2);
            if (!r) return;
            if (r->cls != CLASS_UAV || kind == NONE || kind > 8) {
                missing("这种 AtomicBinOp（做法不是常量）");
                return;
            }
            if (!r->buffer) { // 纹理、类型缓冲：Metal 3.1 起纹理有原子操作（四个分量进、四个分量出，用 x）
                std::string target, elem = component(r->element);
                if (!texture_target(*r, inst, 3, target)) return;
                static const char *const tfns[] = { "atomic_fetch_add", "atomic_fetch_and", "atomic_fetch_or", "atomic_fetch_xor", "atomic_fetch_min",
                                                    "atomic_fetch_max", "atomic_fetch_min", "atomic_fetch_max", "atomic_exchange" };
                if ((kind == 4 || kind == 5) != (elem == "int") && kind >= 4 && kind <= 7) {
                    missing("纹理原子的有无符号和格式不一样");
                    return;
                }
                if (elem != "int" && elem != "uint") {
                    missing("浮点纹理上的原子");
                    return;
                }
                std::string t = type_name(inst.type);
                if (t == "long" && !r->heap.empty()) {
                    missing("描述符堆里取的纹理上的 64 位原子");
                    return;
                }
                if (t == "long") { // 64 位：Metal 只有 ulong 纹理上的取大、取小（苹果 8 代起），不答原值
                    if (!options.wide_texture_atomics) {
                        missing("64 位纹理原子（这块显卡没有，要 M2 起）");
                        return;
                    }
                    if (kind != 6 && kind != 7) {
                        missing("64 位纹理原子的这种做法（" + std::to_string(kind) + "）");
                        return;
                    }
                    if (used(inst.value)) {
                        missing("用了 64 位纹理原子答回来的原值");
                        return;
                    }
                    wide.insert(std::make_pair((unsigned)r->cls, r->id));
                    body += "    " + resource_name(*r) + (kind == 7 ? ".atomic_max(" : ".atomic_min(") + target + ", as_type<ulong>(" + name(inst.args[6]) + "));\n";
                    body += "    long " + v + " = 0;\n";
                    return;
                }
                std::string call = resource_name(*r) + "." + tfns[kind] + "(" + target + ", " + elem + "4(as_type<" + elem + ">(" + name(inst.args[6]) + "))).x";
                if (s.stage == STAGE_COMPUTE || s.stage == STAGE_PIXEL) {
                    lane_index = true;
                    call = "simd_shuffle(" + call + ", ushort(lane))";
                }
                body += "    " + t + " " + v + " = as_type<" + t + ">(" + call + ");\n";
                return;
            }
            std::string base = r->shape == 12
                                   ? "((" + word(inst.args[3]) + " * " + std::to_string(r->stride) + "u + " + word(inst.args[4]) + ") >> 2)"
                                   : "(" + word(inst.args[3]) + " >> 2)";
            if (type_name(inst.type) == "long") {
                missing("缓冲上的 64 位原子");
                return;
            }
            static const char *const fns[] = { "add", "and", "or", "xor", "min", "max", "min", "max", "exchange" };
            bool is_signed = kind == 4 || kind == 5;
            std::string t = type_name(inst.type), atomic = is_signed ? "atomic_int" : "atomic_uint", value_type = is_signed ? "int" : "uint";
            std::string target = "(device " + atomic + " *)&" + resource_name(*r) + "[" + base + "]";
            std::string call = std::string(kind == 8 ? "atomic_exchange_explicit(" : "atomic_fetch_") + (kind == 8 ? "" : std::string(fns[kind]) + "_explicit(") + target +
                               ", as_type<" + value_type + ">(" + name(inst.args[6]) + "), memory_order_relaxed)";
            // 苹果的编译器把「地址、值全组一样」的原子合成一次，答回来的原值却被当成全组一样，再拿去做原子就错（实测：
            // 64 个线程各加 1，再把原值加进另一格，答 1024 不是 2016）。按自己的线程号洗一次，它就知道每个线程不一样了
            if (s.stage == STAGE_COMPUTE || s.stage == STAGE_PIXEL) {
                lane_index = true;
                call = "simd_shuffle(" + call + ", ushort(lane))";
            }
            body += "    " + t + " " + v + " = as_type<" + t + ">(" + call + ");\n";
            return;
        }
        case 79: { // AtomicCompareExchange(uav, offset0..2, compare, new)：答原来的值。弱的比较交换失败了但原值等于比较值时再来，就是强的。
                   // 来回有数：纹理外面的格子 Metal 一直答「没换成、原值 0」，比较值正好是 0 就永远出不来，显卡卡死（v5-70 审查员撞上的，探针 cas_）
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            std::string t = type_name(inst.type), ev = "e" + std::to_string(inst.value), cmp = word(inst.args[5]),
                        desired = word(inst.args[6]);
            if (r->cls != CLASS_UAV) {
                missing("这种 AtomicCompareExchange");
                return;
            }
            if (t == "long") {
                missing("64 位的比较交换");
                return;
            }
            if (r->buffer) {
                std::string base = r->shape == 12
                                       ? "((" + word(inst.args[2]) + " * " + std::to_string(r->stride) + "u + " + word(inst.args[3]) + ") >> 2)"
                                       : "(" + word(inst.args[2]) + " >> 2)";
                body += "    uint " + ev + " = " + cmp + ";\n    for (uint n = 0u; n < 4096u && !atomic_compare_exchange_weak_explicit((device atomic_uint *)&" + resource_name(*r) + "[" + base + "], &" + ev +
                        ", " + desired + ", memory_order_relaxed, memory_order_relaxed) && " + ev + " == " + cmp + "; n++) {}\n";
            } else {
                std::string target, elem = component(r->element);
                if (!texture_target(*r, inst, 2, target)) return;
                if (elem != "int" && elem != "uint") {
                    missing("浮点纹理上的比较交换");
                    return;
                }
                body += "    " + elem + "4 " + ev + "4 = " + elem + "4(as_type<" + elem + ">(" + cmp + "));\n    for (uint n = 0u; n < 4096u && !" + resource_name(*r) + ".atomic_compare_exchange_weak(" +
                        target + ", &" + ev + "4, " + elem + "4(as_type<" + elem + ">(" + desired + "))) && as_type<uint>(" + ev + "4.x) == " + cmp + "; n++) {}\n";
                body += "    uint " + ev + " = as_type<uint>(" + ev + "4.x);\n";
            }
            std::string result = ev;
            if (s.stage == STAGE_COMPUTE || s.stage == STAGE_PIXEL) {
                lane_index = true;
                result = "simd_shuffle(" + ev + ", ushort(lane))";
            }
            body += "    " + t + " " + v + " = as_type<" + t + ">(" + result + ");\n";
            return;
        }
        case 123: { // QuadOp(value, op)：0 读左右的邻居，1 读上下的，2 读对角的
            uint64_t kind = arg_int(2);
            if (kind > 2) {
                missing("QuadOp 的做法不是常量");
                return;
            }
            body += "    " + type_name(inst.type) + " " + v + " = " + lanes_of(inst.type, "quad_shuffle_xor(", name(inst.args[1]), ", ushort(" + std::to_string(kind + 1) + "))") + ";\n";
            return;
        }
        case 91: // Coverage()：像素着色器的覆盖掩码输入
            if (s.stage != STAGE_PIXEL) {
                missing("像素着色器以外的 Coverage");
                return;
            }
            input_coverage = true;
            body += "    int " + v + " = as_type<int>(coverage);\n";
            return;
        case 90: // SampleIndex()：按采样跑的像素着色器里，这是第几个采样
            if (s.stage != STAGE_PIXEL) {
                missing("像素着色器以外的 SampleIndex");
                return;
            }
            sample_id = true;
            body += "    int " + v + " = int(sample);\n";
            return;
        case 135: // WaveAllBitCount(condition)：这个波里几条道是真
            body += "    int " + v + " = int(popcount(ulong(simd_ballot(" + name(inst.args[1]) + "))));\n";
            return;
        case 136: // WavePrefixBitCount(condition)：前面的道里几条是真
            body += "    int " + v + " = int(simd_prefix_exclusive_sum(uint(" + name(inst.args[1]) + ")));\n";
            return;
        default: missing("dx.op 第 " + std::to_string(op) + " 号"); return;
        }
    }

    void extract(const Inst &inst)
    {
        auto at = aggregates.find(inst.args.empty() ? NONE : inst.args[0]);
        if (at == aggregates.end() || inst.extra.size() != 1) {
            auto by = made_by_op.find(inst.args.empty() ? NONE : inst.args[0]);
            missing(by != made_by_op.end() ? "EXTRACTVAL（dx.op 第 " + std::to_string(by->second) + " 号答的）" : "EXTRACTVAL（不是 dx.op 答的）");
            return;
        }
        const Aggregate &a = at->second;
        unsigned k = (unsigned)inst.extra[0];
        if (k > 3) {
            missing("读资源的状态位（CheckAccessFullyMapped）");
            return;
        }
        std::string type = type_name(inst.type), from;
        if (!a.parts.empty()) {
            if (k >= a.parts.size()) {
                missing("EXTRACTVAL 的下标超出");
                return;
            }
            body += "    " + type + " " + name(inst.value) + " = " + a.parts[k] + ";\n";
            return;
        }
        if (!a.buffer.empty() && a.words == 2) {
            from = std::string("uint2(*(") + (a.constant ? "constant" : "const device") + " packed_uint2 *)&" + a.buffer + "[" + a.base + " + " + std::to_string(2 * k) + "])";
            body += "    " + type + " " + name(inst.value) + " = as_type<" + type + ">(" + from + ");\n";
            return;
        }
        if (a.count == 1) from = a.var;
        else from = a.var + "[" + std::to_string(k - a.first) + "]";
        if (a.element != type) from = "as_type<" + type + ">(" + from + ")";
        body += "    " + type + " " + name(inst.value) + " = " + from + ";\n";
    }

    void compare(const Inst &inst)
    {
        std::string a = name(inst.args[0]), b = name(inst.args[1]), result;
        unsigned p = inst.opcode;
        const Type *t = m.type(m.type_of(inst.args[0]));
        if (t && t->kind == TypeKind::Vector) {
            missing("向量比较");
            return;
        }
        // 快速数学下编译器当 NaN 不存在，把 !(a <= b) 改成 a > b：程序拿比较来挡 NaN 的就挡不住了（探针 strict 几行）
        std::string real = type_name(m.type_of(inst.args[0]));
        if (p >= 1 && p <= 14 && inst.exact && scalar_real(real)) {
            static const char *const names[] = { "", "oeq", "ogt", "oge", "olt", "ole", "one", "ord", "uno", "ueq", "ugt", "uge", "ult", "ule", "une" };
            result = helper(names[p], real) + "(" + a + ", " + b + ")";
        } else if (p <= 15) { // 浮点：1 到 6 是「有序」（有 NaN 就假），9 到 14 是「无序」（有 NaN 就真）
            switch (p) {
            case 0: result = "false"; break;
            case 1: result = a + " == " + b; break;
            case 2: result = a + " > " + b; break;
            case 3: result = a + " >= " + b; break;
            case 4: result = a + " < " + b; break;
            case 5: result = a + " <= " + b; break;
            case 6: result = "(" + a + " < " + b + " || " + a + " > " + b + ")"; break;
            case 7: result = "(!isnan(" + a + ") && !isnan(" + b + "))"; break;
            case 8: result = "(isnan(" + a + ") || isnan(" + b + "))"; break;
            case 9: result = "!(" + a + " < " + b + " || " + a + " > " + b + ")"; break;
            case 10: result = "!(" + a + " <= " + b + ")"; break;
            case 11: result = "!(" + a + " < " + b + ")"; break;
            case 12: result = "!(" + a + " >= " + b + ")"; break;
            case 13: result = "!(" + a + " > " + b + ")"; break;
            case 14: result = a + " != " + b; break;
            default: result = "true"; break;
            }
        } else if (p >= 32 && p <= 41) { // 整数：34 到 37 按无符号比
            static const char *const symbols[] = { "==", "!=", ">", ">=", "<", "<=", ">", ">=", "<", "<=" };
            std::string type = type_name(m.type_of(inst.args[0]));
            if (p >= 34 && p <= 37 && type != "bool") result = type == "int" ? as_uint(a) + " " + symbols[p - 32] + " " + as_uint(b) : "as_type<u" + type + ">(" + a + ") " + symbols[p - 32] + " as_type<u" + type + ">(" + b + ")";
            else result = a + " " + symbols[p - 32] + " " + b;
        } else {
            missing("比较谓词 " + std::to_string(p));
            return;
        }
        if (p <= 15) define_real(inst, "bool", result);
        else define(inst.value, "bool", result);
    }

    void choose(const Inst &inst)
    {
        const Type *t = m.type(inst.type);
        std::string type = type_name(inst.type);
        if (t && t->kind == TypeKind::Vector)
            define(inst.value, type, "select(" + name(inst.args[2]) + ", " + name(inst.args[1]) + ", " + name(inst.args[0]) + ")");
        else define(inst.value, type, name(inst.args[0]) + " ? " + name(inst.args[1]) + " : " + name(inst.args[2]));
    }

    // 标了 precise 的运算：写成小函数，函数里关掉快速数学和乘加合并（Metal 着色语言说明「Math mode」那一节的两个 pragma）；
    // 内联以后别的运算照样快。Metal 默认的快速数学会把 (大 - 大) + (小 - 小) 改成先减小的，离原点远的位置就只剩几位有效（探针 precise 几行）
    std::set<std::pair<unsigned, std::string>> exact_used; // {子号，5 是乘了再加；类型}
    // 要求精确的比不要求的多时（影之刃零的着色器里八成半的四则要求精确），反过来写：整个文件精确，不要求的框起来放开。
    // 一处一个小函数调用，苹果编译器光把它们展开就要一半的时间：两万行的那个 1353 → 729 毫秒，机器码照旧（v5-70）
    bool strict = false;
    void choose_strict()
    {
        size_t exacts = 0, looses = 0;
        loose_use.assign(m.values.size(), false);
        for (const Inst &inst : m.body) {
            if (!real_math(inst)) continue;
            (inst.exact ? exacts : looses)++;
            if (!inst.exact)
                for (unsigned a : inst.args)
                    if (a < loose_use.size()) loose_use[a] = true;
        }
        strict = exacts > looses;
    }
    bool real_math(const Inst &inst) const // 浮点的四则、比较、乘加、点乘、取大取小、一元函数
    {
        auto real = [&](unsigned type) {
            const Type *t = m.type(type);
            if (t && t->kind == TypeKind::Vector && !t->elems.empty()) t = m.type(t->elems[0]);
            return t && (t->kind == TypeKind::Float || t->kind == TypeKind::Half);
        };
        if (inst.code == 2) return real(inst.type);
        if (inst.code == 28) return !inst.args.empty() && real(m.type_of(inst.args[0]));
        if (inst.code != 34 || inst.args.empty() || !real(inst.type)) return false;
        uint64_t op = int_constant(inst.args[0]);
        return (op >= 6 && op <= 7) || (op >= 12 && op <= 29) || op == 35 || op == 36 || op == 46 || (op >= 54 && op <= 56);
    }
    std::string exact(unsigned op, const std::string &type, const std::string &a, const std::string &b, const std::string &c = "")
    {
        static const char *const signs[] = { " + ", " - ", " * ", " / ", " / ", " * " };
        if (strict) return "(" + a + signs[op] + b + (op == 5 ? " + " + c : "") + ")";
        return exact(op, type) + "(" + a + ", " + b + (op == 5 ? ", " + c : "") + ")";
    }
    std::string exact(unsigned op, const std::string &type)
    {
        static const char *const names[] = { "add", "sub", "mul", "div", "div", "mad" };
        exact_used.insert({ op == 4 ? 3 : op, type });
        return std::string("exact_") + names[op] + "_" + type;
    }
    // 同样是小函数，别的运算：比较（叫 LLVM 语言手册里的谓词名）、取大取小、夹到 0 到 1。都要照规矩管 NaN
    std::set<std::pair<std::string, std::string>> helpers_used;
    static bool scalar_real(const std::string &type) { return type == "float" || type == "half"; }
    std::string helper(const std::string &what, const std::string &type)
    {
        helpers_used.insert({ what, type });
        return "exact_" + what + "_" + type;
    }
    std::string exact_functions() const
    {
        std::string out;
        static const std::map<std::string, const char *> bodies = {
            { "oeq", "a == b" }, { "ogt", "a > b" }, { "oge", "a >= b" }, { "olt", "a < b" }, { "ole", "a <= b" }, { "one", "a < b || a > b" }, { "ord", "a == a && b == b" },
            { "uno", "a != a || b != b" }, { "ueq", "!(a < b || a > b)" }, { "ugt", "!(a <= b)" }, { "uge", "!(a < b)" }, { "ult", "!(a >= b)" }, { "ule", "!(a > b)" }, { "une", "a != b" },
            { "max", "precise::fmax(a, b)" }, { "min", "precise::fmin(a, b)" }, { "saturate", "precise::saturate(a)" }, // 精确版只有单精度的，半精度的自己写
            { "max half", "a != a ? b : b != b ? a : a >= b ? a : b" }, { "min half", "a != a ? b : b != b ? a : a < b ? a : b" }, { "saturate half", "a > 0 ? (a < 1 ? a : 1) : 0" },
        };
        for (const auto &one : helpers_used) {
            bool number = one.first == "max" || one.first == "min" || one.first == "saturate";
            out += "static inline " + (number ? one.second : std::string("bool")) + " exact_" + one.first + "_" + one.second + "(" + one.second + " a" +
                   (one.first == "saturate" ? "" : ", " + one.second + " b") + ")\n{\n#pragma METAL fp math_mode(safe)\n    return " + bodies.at(number && one.second == "half" ? one.first + " half" : one.first) + ";\n}\n";
        }
        for (const auto &one : exact_used) {
            static const char *const names[] = { "add", "sub", "mul", "div", "", "mad" }, *const how[] = { "a + b", "a - b", "a * b", "a / b", "", "a * b + c" };
            out += "static inline " + one.second + " exact_" + names[one.first] + "_" + one.second + "(" + one.second + " a, " + one.second + " b" +
                   (one.first == 5 ? ", " + one.second + " c" : "") + ")\n{\n#pragma METAL fp math_mode(safe)\n#pragma METAL fp contract(off)\n    return " +
                   how[one.first] + ";\n}\n";
        }
        return out;
    }

    void binop(const Inst &inst)
    {
        // 子号：0 加 1 减 2 乘 3 无符号除 4 有符号除 5 无符号余 6 有符号余 7 左移 8 逻辑右移 9 算术右移 10 与 11 或 12 异或
        const Type *t = m.type(inst.type);
        const Type *scalar = t && t->kind == TypeKind::Vector ? m.type(t->elems[0]) : t;
        bool real = scalar && (scalar->kind == TypeKind::Float || scalar->kind == TypeKind::Half);
        bool boolean = scalar && scalar->kind == TypeKind::Int && scalar->bits == 1;
        static const char *const symbols[] = { "+", "-", "*", "/", "/", "%", "%", "<<", ">>", ">>", "&", "|", "^" };
        if (inst.opcode > 12) {
            missing("BINOP 子号 " + std::to_string(inst.opcode));
            return;
        }
        std::string a = name(inst.args[0]), b = name(inst.args[1]), type = type_name(inst.type), sym = symbols[inst.opcode], result;
        if (real && inst.exact && inst.opcode <= 4) result = exact(inst.opcode, type, a, b);
        else if (real) result = inst.opcode == 5 || inst.opcode == 6 ? "fmod(" + a + ", " + b + ")" : a + " " + sym + " " + b;
        else if (boolean) result = a + " " + sym + " " + b;
        else {
            std::string u = "u" + type;
            auto unsig = [&](const std::string &x) { return type == "int" ? as_uint(x) : "as_type<" + u + ">(" + x + ")"; };
            // 16 位的算完会被提升成 int：先转回同样宽的无符号再照位转；移位数按位宽取低几位（DXIL：16 位取 4 位、32 位 5 位、64 位 6 位）
            unsigned most = (scalar && scalar->bits ? scalar->bits : 32) - 1;
            std::string mask = std::to_string(most);
            uint64_t by_constant = int_constant(inst.args[1]);
            std::string by = by_constant != NONE ? std::to_string(by_constant & most) : "(" + (inst.opcode == 9 ? b : unsig(b)) + " & " + mask + ")";
            switch (inst.opcode) {
            case 0: case 1: case 2: case 3: case 5: case 10: case 11: case 12: // 按无符号算：回绕有定义
                result = "as_type<" + type + ">(" + u + "(" + unsig(a) + " " + sym + " " + unsig(b) + "))";
                if (inst.opcode == 3 || inst.opcode == 5) { // 除以 0：商、余数都是全 1（探针 math_*）；除数是不为 0 的常数就不用管
                    uint64_t by = int_constant(inst.args[1]);
                    if (by == NONE || by == 0) result = "(" + b + " == 0 ? " + type + "(-1) : " + result + ")";
                }
                break;
            case 7: result = "as_type<" + type + ">(" + u + "(" + unsig(a) + " << " + by + "))"; break;
            case 8: result = "as_type<" + type + ">(" + u + "(" + unsig(a) + " >> " + by + "))"; break;
            case 9: result = type + "(" + a + " >> " + by + ")"; break;
            default: result = a + " " + sym + " " + b; break; // 有符号的除、余
            }
        }
        if (real) define_real(inst, type, result);
        else define(inst.value, type, result);
    }

    void cast(const Inst &inst)
    {
        // 子号：0 trunc 1 zext 2 sext 3 fptoui 4 fptosi 5 uitofp 6 sitofp 7 fptrunc 8 fpext 9 ptrtoint 10 inttoptr 11 bitcast
        const Type *target = m.type(inst.type);
        if (target && target->kind == TypeKind::Pointer) { // 指针换类型（多半是给 llvm.lifetime 的 i8*）：不出代码，读写它时才算缺
            if (inst.opcode == 11) {
                recast.insert(inst.value);
                recast_from[inst.value] = inst.args[0];
                real_type[inst.value] = stored_type(inst.args[0]);
            } else missing("整数转指针");
            return;
        }
        std::string to = type_name(inst.type), from = name(inst.args[0]);
        std::string expr;
        switch (inst.opcode) {
        case 0:
        case 2:
        case 4:
        case 6:
        case 7:
        case 8: expr = to + "(" + from + ")"; break;
        case 1: expr = to + "(as_type<u" + type_name(m.type_of(inst.args[0])) + ">(" + from + "))"; break;
        case 3: expr = to + "(u" + to + "(" + from + "))"; break;
        case 5: expr = to + "(as_type<u" + type_name(m.type_of(inst.args[0])) + ">(" + from + "))"; break;
        case 11: expr = "as_type<" + to + ">(" + from + ")"; break;
        default: missing("CAST 子号 " + std::to_string(inst.opcode)); return;
        }
        if (type_name(m.type_of(inst.args[0])) == "bool") { // 一位的数（LLVM 语言手册的 zext、sext、uitofp、sitofp）
            if (inst.opcode == 1 || inst.opcode == 5) expr = to + "(" + from + ")";                    // 不带符号：真是 1、假是 0
            if (inst.opcode == 2 || inst.opcode == 6) expr = "(" + from + " ? " + to + "(-1) : " + to + "(0))"; // 带符号：唯一的一位就是符号位，真是 -1
        }
        if (inst.opcode == 0 && to == "bool") expr = "((" + from + " & 1) != 0)"; // 截成一位取最低位，不是「不为 0」
        define(inst.value, to, expr);
    }

    // 一条指令写成 Metal（PHI 和跳转在 flow 里写）
    // ---- 内存：全局变量、局部数组、GEP、读写 ----
    // 声明：标量、向量直接写；数组在名字后面加 [N]，套着的一层层加
    std::string declarator(unsigned type, const std::string &var)
    {
        const Type *t = m.type(type);
        std::string dims;
        while (t && t->kind == TypeKind::Array) {
            dims += "[" + std::to_string(t->count) + "]";
            type = t->elems[0];
            t = m.type(type);
        }
        if (t && t->kind == TypeKind::Struct) missing("结构类型的内存");
        return type_name(type) + " " + var + dims;
    }
    std::string constant_text(unsigned value, unsigned type)
    {
        const Constant *c = m.constant(value);
        const Type *t = m.type(type);
        if (!c || !t) {
            missing("初值不是常量");
            return "{}";
        }
        if (t->kind != TypeKind::Array && t->kind != TypeKind::Vector) return name(value);
        if (c->kind == Constant::Null || c->kind == Constant::Undef) return "{}";
        std::string list;
        const Type *e = m.type(t->elems[0]);
        for (size_t i = 0; i < c->elems.size(); i++) {
            std::string item;
            if (c->kind == Constant::Aggregate) item = constant_text((unsigned)c->elems[i], t->elems[0]);
            else if (c->kind == Constant::Data && e && e->kind == TypeKind::Float) {
                char text[48];
                snprintf(text, sizeof text, "as_type<float>(0x%08xu)", (unsigned)c->elems[i]);
                item = text;
            } else if (c->kind == Constant::Data && e && e->kind == TypeKind::Int) item = std::to_string((int64_t)(int32_t)c->elems[i]);
            else {
                missing("这种常量表");
                return "{}";
            }
            list += (i ? ", " : "") + item;
        }
        return "{" + list + "}";
    }
    // 指针指的那块地方的类型：换过类型的按真正的，别的按 IR 里写的
    // 常量表达式里给指针换类型（bitcast 全局变量）：和 bitcast 指令一样记下，读写时再转
    void constant_recast(unsigned value)
    {
        if (recast_from.count(value)) return;
        const Constant *c = m.constant(value);
        const Type *t = m.type(m.type_of(value));
        if (!c || c->kind != Constant::Cast || c->bits != 11 || c->elems.empty() || !t || t->kind != TypeKind::Pointer) return;
        unsigned source = (unsigned)c->elems[0];
        recast.insert(value);
        recast_from[value] = source;
        real_type[value] = stored_type(source);
    }
    unsigned stored_type(unsigned ptr)
    {
        constant_recast(ptr);
        auto real = real_type.find(ptr);
        if (real != real_type.end()) return real->second;
        const Type *pt = m.type(m.type_of(ptr));
        return pt && pt->kind == TypeKind::Pointer && !pt->elems.empty() ? pt->elems[0] : NONE;
    }
    // 标量有几位（不是标量答 0）
    unsigned scalar_bits(unsigned type)
    {
        const Type *t = m.type(type);
        if (!t) return 0;
        switch (t->kind) {
        case TypeKind::Half: return 16;
        case TypeKind::Float: return 32;
        case TypeKind::Double: return 64;
        case TypeKind::Int: return t->bits;
        default: return 0;
        }
    }
    std::string pointer(unsigned value)
    {
        auto at = pointers.find(value);
        if (at != pointers.end()) return at->second;
        constant_recast(value);
        auto source = recast_from.find(value);
        if (source != recast_from.end()) return pointers[value] = pointer(source->second); // 换类型不挪地方：还是那块，读写时再转
        if (value < m.values.size() && m.values[value].kind == Value::Global) {
            const Global &g = m.globals[m.values[value].index];
            std::string var = "g" + std::to_string(value);
            if (globals_done.insert(value).second) {
                if (g.space == 3) {
                    if (s.stage != STAGE_COMPUTE) missing("计算着色器以外的组内共享内存");
                    prologue += "    threadgroup " + declarator(g.type, var) + ";\n";
                } else if (g.space == 0 && g.constant && g.init != NONE) {
                    program_scope += "constant " + declarator(g.type, var) + " = " + constant_text(g.init, g.type) + ";\n";
                } else if (g.space == 0) {
                    prologue += "    " + declarator(g.type, var) + (g.init != NONE ? " = " + constant_text(g.init, g.type) : std::string(" = {}")) + ";\n";
                } else missing("地址空间 " + std::to_string(g.space) + " 的全局变量");
            }
            return pointers[value] = var;
        }
        if (const Constant *c = m.constant(value)) {
            if (c->kind == Constant::Gep && !c->elems.empty()) {
                std::vector<unsigned> args(c->elems.begin(), c->elems.end());
                std::string expr;
                if (gep(args, value, expr)) return pointers[value] = expr;
                return "g_bad";
            }
        }
        std::string from = "?";
        if (const Constant *c = m.constant(value)) from = "常量，种类 " + std::to_string((int)c->kind);
        for (const Inst &i : m.body)
            if (i.value == value) from = "位码指令 " + std::to_string(i.code) + (i.code == 3 ? " 子号 " + std::to_string(i.opcode) : std::string());
        missing("指针不是全局变量、局部数组或 GEP 来的（" + from + "）");
        return "g_bad";
    }
    // GEP [指针, 下标…]：第一个下标跨过指针本身（只认 0），后面的是数组下标
    bool gep(const std::vector<unsigned> &args, unsigned value, std::string &base)
    {
        base = pointer(args[0]);
        if (args.size() < 2 || int_constant(args[1]) != 0) {
            missing("GEP 带指针运算（第一个下标不是 0）");
            return false;
        }
        unsigned cur = stored_type(args[0]); // 换过类型的指针按那块地方真正的类型往下走
        for (size_t k = 2; k < args.size(); k++) {
            const Type *ct = m.type(cur);
            if (!ct || ct->kind != TypeKind::Array) {
                missing(ct && ct->kind == TypeKind::Struct ? "GEP 取结构成员" : ct && ct->kind == TypeKind::Vector ? "GEP 取向量分量" : "GEP 这种类型");
                return false;
            }
            uint64_t c = int_constant(args[k]);
            if (c != NONE) base += "[" + std::to_string(c) + "]";
            else { // 下标先放进变量：指针在这里算好，后面 PHI 改了下标的变量也不影响
                std::string index = "i" + std::to_string(value) + "_" + std::to_string(k);
                body += "    uint " + index + " = " + word(args[k]) + ";\n";
                base += "[" + index + "]";
            }
            cur = ct->elems[0];
        }
        if (real_type.count(args[0])) real_type[value] = cur;
        return true;
    }
    // 经换过类型的指针读写：一样的类型原样，一样大的标量照位转，别的算缺
    std::string reinterpret(unsigned from, unsigned to, const std::string &expr)
    {
        if (from == to || type_name(from) == type_name(to)) return expr;
        unsigned a = scalar_bits(from), b = scalar_bits(to);
        if (a && a == b && a != 1) return "as_type<" + type_name(to) + ">(" + expr + ")";
        missing("通过换了类型的指针读写（大小或形状不一样）");
        return expr;
    }
    void memory(const Inst &inst)
    {
        switch (inst.code) {
        case 19: { // ALLOCA：每个线程自己的数组
            const Type *pt = m.type(inst.type);
            uint64_t count = int_constant(inst.args[0]);
            if (!pt || pt->kind != TypeKind::Pointer || count != 1) {
                missing("ALLOCA 个数不是 1");
                return;
            }
            std::string var = "a" + std::to_string(inst.value);
            prologue += "    " + declarator(pt->elems[0], var) + " = {};\n";
            pointers[inst.value] = var;
            return;
        }
        case 43: { // GEP
            std::string expr;
            if (gep(inst.args, inst.value, expr)) pointers[inst.value] = expr;
            return;
        }
        case 20: { // LOAD
            std::string from = pointer(inst.args[0]), t = type_name(inst.type);
            if (real_type.count(inst.args[0])) from = reinterpret(stored_type(inst.args[0]), inst.type, from);
            body += "    " + t + " " + name(inst.value) + " = " + from + ";\n";
            return;
        }
        case 44: { // STORE
            std::string value = name(inst.args[1]);
            if (real_type.count(inst.args[0])) value = reinterpret(m.type_of(inst.args[1]), stored_type(inst.args[0]), value);
            body += "    " + pointer(inst.args[0]) + " = " + value + ";\n";
            return;
        }
        case 38: { // ATOMICRMW：组内共享内存的原子。子号 0 换 1 加 2 减 3 与 4 与非 5 或 6 异或 7 有符号大 8 有符号小 9 无符号大 10 无符号小
            static const char *const fns[] = { "atomic_exchange_explicit", "atomic_fetch_add_explicit", "atomic_fetch_sub_explicit", "atomic_fetch_and_explicit",
                                               nullptr, "atomic_fetch_or_explicit", "atomic_fetch_xor_explicit", "atomic_fetch_max_explicit",
                                               "atomic_fetch_min_explicit", "atomic_fetch_max_explicit", "atomic_fetch_min_explicit" };
            std::string t = type_name(inst.type);
            if (inst.opcode > 10 || !fns[inst.opcode] || (t != "int" && t != "uint")) {
                missing("这种 ATOMICRMW（子号 " + std::to_string(inst.opcode) + "）");
                return;
            }
            bool is_unsigned = inst.opcode == 9 || inst.opcode == 10;
            std::string vt = is_unsigned ? "uint" : "int";
            std::string call = std::string(fns[inst.opcode]) + "((threadgroup atomic_" + vt + " *)&" + pointer(inst.args[0]) + ", as_type<" + vt + ">(" +
                               name(inst.args[1]) + "), memory_order_relaxed)";
            if (s.stage == STAGE_COMPUTE) { // 苹果编译器把合成的原子答回来的原值当成全组一样，洗一次（见 AtomicBinOp）
                lane_index = true;
                call = "simd_shuffle(" + call + ", ushort(lane))";
            }
            body += "    " + t + " " + name(inst.value) + " = as_type<" + t + ">(" + call + ");\n";
            return;
        }
        case 46: { // CMPXCHG：组内共享内存的比较交换，答 {原值, 成没成}
            std::string t = type_name(m.type_of(inst.args[1])), ev = "e" + std::to_string(inst.value), ok = "k" + std::to_string(inst.value);
            if (t != "int" && t != "uint") {
                missing("这种 CMPXCHG");
                return;
            }
            std::string target = "(threadgroup atomic_" + t + " *)&" + pointer(inst.args[0]), cmp = name(inst.args[1]);
            body += "    " + t + " " + ev + " = " + cmp + ";\n    bool " + ok + " = false;\n    for (uint n = 0u; n < 4096u && !(" + ok + " = atomic_compare_exchange_weak_explicit(" + target + ", &" + ev +
                    ", " + name(inst.args[2]) + ", memory_order_relaxed, memory_order_relaxed)) && " + ev + " == " + cmp + "; n++) {}\n";
            if (s.stage == STAGE_COMPUTE) {
                lane_index = true;
                body += "    " + ev + " = simd_shuffle(" + ev + ", ushort(lane));\n";
            }
            Aggregate a;
            a.parts = { ev, ok };
            aggregates[inst.value] = a;
            return;
        }
        }
    }

    void statement(const Inst &inst)
    {
        {
            switch (inst.code) {
            case 34: {
                const Value *callee = inst.callee < m.values.size() ? &m.values[inst.callee] : nullptr;
                std::string fn = callee && callee->kind == Value::Function ? m.functions[callee->index].name : std::string();
                if (fn.rfind("dx.op.", 0) == 0) dx_op(inst, fn);
                else if (fn.rfind("llvm.lifetime.", 0) == 0) {} // 只告诉优化器数组什么时候用，不用做
                else missing("调用 " + fn);
                break;
            }
            case 2: binop(inst); break;
            case 3: cast(inst); break;
            case 26: extract(inst); break;
            case 19: case 20: case 38: case 43: case 44: case 46: memory(inst); break;
            case 28: compare(inst); break;
            case 29: choose(inst); break;
            case 10: case 11: case 12: case 15: case 16: break; // 返回、跳转、PHI 在外面写
            default: missing("位码指令 " + std::to_string(inst.code)); break;
            }
        }
    }

    // 位置和深度要一遍一遍地对得上：先只写深度、再按「相等」画颜色的程序，两遍用的是两个着色器，算位置、算深度的那一串却一样，
    // Windows 上算出来一个比特都不差（探针 precise_push_*）。快速数学会看旁边还有什么算式来换次序，两遍就可能差最后一位，像素成片地漏。
    // 所以从写位置、写深度的那几条往回走，路上的运算都按 precise 写，不管程序标没标。像素算深度用的贴图坐标、世界坐标是顶点着色器给的，
    // 两遍的顶点着色器常常不是同一个：像素着色器以外的小数输出全算进来（存下来的顶点着色器里八成多的运算本来就标了）
    void lock_outputs()
    {
        std::vector<unsigned> todo;
        std::vector<bool> seen(m.values.size(), false);
        bool branches = false, memory = false;
        auto want = [&](unsigned value) {
            if (value >= seen.size() || seen[value]) return;
            seen[value] = true;
            if (m.values[value].kind == Value::Instruction) todo.push_back(m.values[value].index);
        };
        std::set<std::array<uint64_t, 3>> written;
        bool twice = false; // 同一个数在好几处写：走哪条分支也算
        for (const Inst &inst : m.body) {
            if (inst.code != 34 || inst.args.size() < 5 || int_constant(inst.args[0]) != 5 || inst.value != NONE) continue; // StoreOutput(5, 编号, 行, 列, 值)
            const Element *e = element(s.outputs, int_constant(inst.args[1]));
            if (!e || ignored_output(*e)) continue;
            if (s.stage == STAGE_PIXEL ? e->system_value < 17 || e->system_value > 19 : !scalar_real(type_name(m.type_of(inst.args[4])))) continue;
            want(inst.args[4]);
            twice |= !written.insert({ int_constant(inst.args[1]), int_constant(inst.args[2]), int_constant(inst.args[3]) }).second;
        }
        auto want_branches = [&] {
            branches = true;
            for (const Inst &other : m.body)
                if (other.code == 11 || other.code == 12)
                    for (unsigned a : other.args) want(a);
        };
        if (twice) want_branches();
        while (!todo.empty()) {
            Inst &inst = m.body[todo.back()];
            todo.pop_back();
            inst.exact = true;
            for (unsigned a : inst.args) want(a);
            if (inst.code == 16 && !branches) want_branches(); // PHI：走哪条边也算
            if (inst.code == 20 && !memory) { // 从局部数组读：写进去的也算
                memory = true;
                for (const Inst &other : m.body)
                    if (other.code == 44)
                        for (unsigned a : other.args) want(a);
            }
        }
    }

    void instructions()
    {
        lock_outputs();
        choose_strict();
        count_pulled();
        find_users();
        if (m.blocks > 1) {
            flow();
            return;
        }
        for (const Inst &inst : m.body) count_uses(0, inst);
        for (const Inst &inst : m.body) statement(inst);
    }

    // ---- 流程控制（不止一个基本块）----
    // DXIL 的控制流是结构化的（dxc 出的都可归约）：回边找循环，写成 while (true)，跳回循环头是 continue、跳到出口是 break；
    // 条件跳转和 switch 在直接后支配点汇合。PHI：边上先把来的值放进影子变量 pN，进块时 vN = pN（几个 PHI 互相换也对）。
    // 值的声明都提到函数开头：循环里定义、循环外用的值也看得见（Metal 的编译器自己再收拾成 SSA）
    struct Block {
        std::vector<size_t> insts; // m.body 里的下标
        std::vector<unsigned> succ, pred;
        std::string code;          // 这一块的语句（不含 PHI、跳转）
    };
    std::vector<Block> blocks;
    // 支配树和后支配树（后支配树多一个虚拟出口，编号是块数）：直接（后）支配者，加上树上先序进出的序号，问「谁支配谁」一次比较
    struct Tree {
        std::vector<unsigned> up;        // 直接支配者；根是自己，走不到的是 NONE
        std::vector<unsigned> in, out;   // 树上先序进出的序号
        bool above(unsigned a, unsigned b) const // a 支配 b（自己支配自己）；走不到的块只被自己支配
        {
            if (a == b) return true;
            if (up[a] == NONE || up[b] == NONE) return false;
            return in[a] <= in[b] && out[b] <= out[a];
        }
    };
    Tree dom, pdom;
    std::vector<unsigned> loop_of_header;     // 循环头 → 循环出口（不是循环头是 NONE - 1）
    std::vector<std::set<unsigned>> loop_body;
    std::vector<std::vector<unsigned>> loop_exits; // 循环头 → 循环体外的后继（出口），可能好几个
    std::string declarations;
    std::unordered_set<std::string> declared; // 只查重，不按次序走
    struct Loop {
        unsigned header;
        std::vector<unsigned> exits; // 好几个出口时，跳出去前记下第几个（kx<循环头>），循环后面按它分头接着写
    };
    std::set<unsigned> sized; // 问了尺寸的缓冲（Metal 缓冲槽号）
    std::vector<Loop> loops; // 写到哪一层循环里了
    int switches = 0;        // 嵌在几层 switch 里（switch 里的 break 跳不出循环）

    // 只声明、不赋 0：SSA 里定义一定支配使用，读之前一定写过；PHI 的影子变量每条进来的边都赋值（undef 进来的赋 0）。
    // 赋 0 本身不花 GPU 的钱，可苹果编译器要多处理一条语句：最大的着色器两万五千个值，编一次 1890 → 1190 毫秒（v5-50 量的）
    void declare(const std::string &type, const std::string &var)
    {
        if (declared.insert(var).second) declarations += "    " + type + " " + var + ";\n";
    }
    // 一块的语句里「类型 名字 = …;」的声明提到开头，这里只留赋值
    std::string hoist(const std::string &code)
    {
        // 行首是「四个空格、类型、空格、名字、空格、等号、空格」；类型和名字都是小写字母开头、后面小写字母数字下划线
        // （以前用 std::regex，大着色器翻译的时间一大半花在这里）
        auto word = [](const std::string &line, size_t at) -> size_t { // 从 at 起的一个词有多长，不是词答 0
            if (at >= line.size() || line[at] < 'a' || line[at] > 'z') return 0;
            size_t end = at + 1;
            while (end < line.size() && ((line[end] >= 'a' && line[end] <= 'z') || (line[end] >= '0' && line[end] <= '9') || line[end] == '_')) end++;
            return end - at;
        };
        std::string out, line;
        size_t at = 0;
        while (at < code.size()) {
            size_t end = code.find('\n', at);
            if (end == std::string::npos) end = code.size();
            line = code.substr(at, end - at);
            at = end + 1;
            if (line.compare(0, 4, "    ") == 0) {
                size_t type = word(line, 4);
                size_t name = type && line.size() > 4 + type && line[4 + type] == ' ' ? word(line, 5 + type) : 0;
                size_t after = 5 + type + name;
                if (name && line.compare(after, 3, " = ") == 0) {
                    std::string var = line.substr(5 + type, name);
                    declare(line.substr(4, type), var);
                    line = "    " + var + " = " + line.substr(after + 3);
                }
            }
            out += line + "\n";
        }
        return out;
    }
    static std::string indent(const std::string &code, int depth)
    {
        std::string pad((size_t)depth * 4, ' '), out;
        size_t at = 0;
        while (at < code.size()) {
            size_t end = code.find('\n', at);
            if (end == std::string::npos) end = code.size();
            out += pad + code.substr(at, end - at) + "\n";
            at = end + 1;
        }
        return out;
    }
    const Inst &terminator(unsigned b) { return m.body[blocks[b].insts.back()]; }
    bool in_loop(unsigned b) { return loops.empty() || loop_body[loops.back().header].count(b); }

    // 支配：迭代到不变（块不多）。后支配加一个虚拟出口（返回、不可达的块都连到它）
    // Cooper、Harvey、Kennedy 的迭代算法（A Simple, Fast Dominance Algorithm）：按逆后序走，直接支配者是各前驱在树上的最近公共祖先。
    // 以前用每块一个位集合求交、迭代到不变，块数平方乘迭代次数，大着色器翻一个要一百多毫秒（v5-45 量的）
    static void build_tree(Tree &t, unsigned root, size_t n, const std::vector<std::vector<unsigned>> &next,
                           const std::vector<std::vector<unsigned>> &prev)
    {
        std::vector<unsigned> order, post(n, NONE); // order：后序；post：块 → 后序号
        std::vector<std::pair<unsigned, size_t>> stack = { { root, 0 } };
        std::vector<bool> seen(n, false);
        seen[root] = true;
        while (!stack.empty()) {
            auto &top = stack.back();
            if (top.second < next[top.first].size()) {
                unsigned q = next[top.first][top.second++];
                if (!seen[q]) seen[q] = true, stack.push_back({ q, 0 });
                continue;
            }
            post[top.first] = (unsigned)order.size();
            order.push_back(top.first);
            stack.pop_back();
        }
        t.up.assign(n, NONE);
        t.up[root] = root;
        for (bool changed = true; changed;) {
            changed = false;
            for (size_t k = order.size() - 1; k-- > 0;) { // 逆后序，跳过根（后序最后一个）
                unsigned b = order[k], best = NONE;
                for (unsigned p : prev[b]) {
                    if (t.up[p] == NONE) continue;
                    if (best == NONE) {
                        best = p;
                        continue;
                    }
                    unsigned x = p, y = best;
                    while (x != y) {
                        while (post[x] < post[y]) x = t.up[x];
                        while (post[y] < post[x]) y = t.up[y];
                    }
                    best = x;
                }
                if (best != t.up[b]) t.up[b] = best, changed = true;
            }
        }
        // 先序进出的序号
        std::vector<std::vector<unsigned>> kids(n);
        for (unsigned b = 0; b < n; b++)
            if (b != root && t.up[b] != NONE) kids[t.up[b]].push_back(b);
        t.in.assign(n, 0);
        t.out.assign(n, 0);
        unsigned clock = 0;
        stack = { { root, 0 } };
        t.in[root] = clock++;
        while (!stack.empty()) {
            auto &top = stack.back();
            if (top.second < kids[top.first].size()) {
                unsigned q = kids[top.first][top.second++];
                t.in[q] = clock++;
                stack.push_back({ q, 0 });
                continue;
            }
            t.out[top.first] = clock++;
            stack.pop_back();
        }
    }
    void dominators()
    {
        size_t n = blocks.size();
        std::vector<std::vector<unsigned>> succ(n), pred(n);
        for (size_t b = 0; b < n; b++) succ[b] = blocks[b].succ, pred[b] = blocks[b].pred;
        build_tree(dom, 0, n, succ, pred);
        // 后支配：反过来的图，从虚拟出口 n 出发；没有后继的块接到 n
        std::vector<std::vector<unsigned>> back(n + 1), forth(n + 1);
        for (size_t b = 0; b < n; b++) {
            forth[b] = blocks[b].succ;
            if (forth[b].empty()) forth[b].push_back((unsigned)n);
            for (unsigned q : forth[b]) back[q].push_back((unsigned)b);
        }
        build_tree(pdom, (unsigned)n, n + 1, back, forth);
    }
    // 直接后支配；虚拟出口和走不到出口的答 NONE
    unsigned merge_of(unsigned b)
    {
        unsigned c = pdom.up[b];
        return c == NONE || c == b || c == blocks.size() ? NONE : c;
    }

    // 边 from → to 上 PHI 的赋值
    std::string edge(unsigned from, unsigned to)
    {
        std::string code;
        for (size_t i : blocks[to].insts) {
            const Inst &phi = m.body[i];
            if (phi.code != 16) continue;
            for (size_t k = 0; k < phi.extra.size(); k++)
                if (phi.extra[k] == from) code += "    p" + std::to_string(phi.value) + " = " + name(phi.args[k]) + ";\n";
        }
        return code;
    }
    static int index_of(const std::vector<unsigned> &list, unsigned x)
    {
        for (size_t i = 0; i < list.size(); i++)
            if (list[i] == x) return (int)i;
        return -1;
    }
    // to 是不是哪一层循环的头或出口（走到那里要 continue、break，不能接着写）
    bool loop_target(unsigned to)
    {
        for (const Loop &l : loops)
            if (to == l.header || index_of(l.exits, to) >= 0) return true;
        return false;
    }
    // 从 from 跳到 to：先给 to 的 PHI 赋值，再走过去
    std::string jump(unsigned from, unsigned to, unsigned merge) { return edge(from, to) + go(to, merge); }
    // 走到 to：循环头是 continue，循环出口是 break（好几个出口先记下第几个），汇合点什么都不写，别的接着写那一块。
    // 跳到外层循环的头或出口，对里层来说也是出口（在里层的循环体外），所以先跳出里层，到外层再 continue、break
    std::string go(unsigned to, unsigned merge)
    {
        if (!loops.empty()) {
            const Loop &l = loops.back();
            if (to == l.header) return "    continue;\n";
            int k = index_of(l.exits, to);
            if (k >= 0) {
                if (switches) missing("switch 里跳出循环");
                if (l.exits.size() > 1) return "    kx" + std::to_string(l.header) + " = " + std::to_string(k) + ";\n    break;\n";
                return "    break;\n";
            }
        }
        if (loop_target(to)) missing("跳出不止一层循环");
        if (to == merge) return "";
        return region(to, merge);
    }
    // 几个块共同的后支配里离它们最近的那个（被其余的都后支配）；虚拟出口答 NONE
    unsigned common_merge(const std::vector<unsigned> &from)
    {
        // 后支配树上的最近公共祖先
        unsigned c = NONE;
        for (unsigned b : from) {
            if (pdom.up[b] == NONE) return NONE;
            if (c == NONE) {
                c = b;
                continue;
            }
            while (!pdom.above(c, b)) c = pdom.up[c];
        }
        return c == NONE || c == blocks.size() ? NONE : c;
    }
    // 从 b 写到 stop 为止（不含 stop）
    std::string region(unsigned b, unsigned stop, bool loop_entered = false)
    {
        std::string code;
        while (b != NONE && b != stop) {
            if (b >= blocks.size()) {
                missing("跳到坏的块");
                return code;
            }
            if (loop_of_header[b] != NONE - 1 && !loop_entered) {
                Loop loop = { b, loop_exits[b] };
                if (loop.exits.size() > 1) declare("int", "kx" + std::to_string(b));
                loops.push_back(loop);
                int saved = switches;
                switches = 0;
                code += "    while (true) {\n" + indent(region(b, NONE, true), 1) + "    }\n";
                switches = saved;
                loops.pop_back();
                if (loop.exits.size() <= 1) {
                    b = loop.exits.empty() ? NONE : loop.exits[0];
                    continue;
                }
                // 好几个出口：按记下的号分头写，到出口们共同的后支配点汇合（汇合点在外层循环外时各支自己 break、continue、return）
                unsigned merge = common_merge(loop.exits);
                if (merge != NONE && !in_loop(merge)) merge = NONE;
                for (size_t k = 0; k < loop.exits.size(); k++) {
                    std::string one = go(loop.exits[k], merge);
                    code += (k == 0 ? "    if (kx" : "    else if (kx") + std::to_string(b) + " == " + std::to_string(k) + ") {\n" + indent(one, 1) + "    }\n";
                }
                if (merge == NONE || merge == stop) return code;
                if (loop_target(merge)) return code + go(merge, stop);
                b = merge;
                continue;
            }
            loop_entered = false;
            if (!in_loop(b)) {
                missing("循环里走到了循环外面");
                return code;
            }
            for (size_t i : blocks[b].insts) {
                const Inst &phi = m.body[i];
                if (phi.code == 16) code += "    v" + std::to_string(phi.value) + " = p" + std::to_string(phi.value) + ";\n";
            }
            code += blocks[b].code;
            const Inst &t = terminator(b);
            if (t.code == 10) { // RET
                code += s.stage == STAGE_COMPUTE || s.stage == STAGE_GEOMETRY ? "    return;\n" : "    return out;\n";
                return code;
            }
            if (t.code == 15) return code; // UNREACHABLE
            if (t.code == 11 && t.extra.size() == 1) { // 无条件跳
                unsigned to = (unsigned)t.extra[0];
                if (loop_target(to) || to == stop) return code + jump(b, to, stop);
                code += edge(b, to);
                b = to;
                continue;
            }
            unsigned merge = merge_of(b);
            if (merge != NONE && !in_loop(merge)) merge = NONE; // 汇合点在循环外：各支都以 break、continue、return 结束
            if (t.code == 11) { // 条件跳 [真, 假]
                unsigned yes = (unsigned)t.extra[0], no = (unsigned)t.extra[1];
                std::string a = jump(b, yes, merge), c = jump(b, no, merge);
                code += "    if (" + name(t.args[0]) + ") {\n" + indent(a, 1) + "    }";
                code += c.empty() ? std::string("\n") : " else {\n" + indent(c, 1) + "    }\n";
            } else if (t.code == 12) { // SWITCH [默认, (值, 块)…]
                switches++;
                std::string cases;
                for (size_t k = 1; k + 1 < t.extra.size(); k += 2) {
                    uint64_t value = int_constant((unsigned)t.extra[k]);
                    if (value == NONE) missing("switch 的情况不是常量");
                    cases += "    case " + std::to_string((int64_t)(int32_t)value) + ": {\n" + indent(jump(b, (unsigned)t.extra[k + 1], merge), 1) + "    } break;\n";
                }
                cases += "    default: {\n" + indent(jump(b, (unsigned)t.extra[0], merge), 1) + "    } break;\n";
                switches--;
                code += "    switch (as_type<int>(" + name(t.args[0]) + ")) {\n" + cases + "    }\n";
            } else {
                missing("这种跳转（位码指令 " + std::to_string(t.code) + "）");
                return code;
            }
            if (merge == NONE || merge == stop) return code;
            if (!loops.empty() && merge == loops.back().header) return code; // 回到循环头：while 的末尾自己接着转
            b = merge;
        }
        return code;
    }

    void flow()
    {
        // 切块：返回、跳转、switch、不可达结束一块
        blocks.assign(1, Block());
        for (size_t i = 0; i < m.body.size(); i++) {
            blocks.back().insts.push_back(i);
            unsigned c = m.body[i].code;
            if ((c == 10 || c == 11 || c == 12 || c == 15) && i + 1 < m.body.size()) blocks.push_back(Block());
        }
        size_t n = blocks.size();
        if (n != m.blocks) missing("基本块数对不上");
        for (unsigned b = 0; b < n; b++) {
            const Inst &t = terminator(b);
            if (t.code == 11) blocks[b].succ.assign(t.extra.begin(), t.extra.end());
            if (t.code == 12) {
                blocks[b].succ.push_back((unsigned)t.extra[0]);
                for (size_t k = 2; k < t.extra.size(); k += 2) blocks[b].succ.push_back((unsigned)t.extra[k]);
            }
            for (unsigned q : blocks[b].succ) {
                if (q >= n) {
                    missing("跳到坏的块");
                    return;
                }
                if (std::find(blocks[q].pred.begin(), blocks[q].pred.end(), b) == blocks[q].pred.end()) blocks[q].pred.push_back(b);
            }
        }
        dominators();
        // 循环：回边 u → h（h 支配 u）；循环体是 h 加上不经过 h 能走到 u 的块；出口是循环体外的后继，只认一个
        loop_of_header.assign(n, NONE - 1);
        loop_body.assign(n, std::set<unsigned>());
        loop_exits.assign(n, std::vector<unsigned>());
        for (unsigned u = 0; u < n; u++)
            for (unsigned h : blocks[u].succ) {
                if (!dom.above(h, u)) continue;
                std::set<unsigned> &body_set = loop_body[h];
                body_set.insert(h);
                std::vector<unsigned> work = { u };
                while (!work.empty()) {
                    unsigned x = work.back();
                    work.pop_back();
                    if (!body_set.insert(x).second) continue;
                    for (unsigned p : blocks[x].pred) work.push_back(p);
                }
                loop_of_header[h] = NONE;
            }
        for (unsigned h = 0; h < n; h++) {
            if (loop_of_header[h] == NONE - 1) continue;
            std::set<unsigned> exits;
            for (unsigned x : loop_body[h])
                for (unsigned q : blocks[x].succ)
                    if (!loop_body[h].count(q)) exits.insert(q);
            loop_exits[h].assign(exits.begin(), exits.end());
            loop_of_header[h] = exits.empty() ? NONE : *exits.begin();
        }
        // 每块的语句（先数每个值在哪块用了几次，好把只用一次的纯运算内联）
        for (unsigned b = 0; b < n; b++)
            for (size_t i : blocks[b].insts) count_uses(b, m.body[i]);
        for (unsigned b = 0; b < n; b++) {
            current_block = b;
            std::string saved;
            saved.swap(body);
            for (size_t i : blocks[b].insts) {
                const Inst &inst = m.body[i];
                if (inst.code == 16) {
                    declare(type_name(inst.type), "v" + std::to_string(inst.value));
                    declare(type_name(inst.type), "p" + std::to_string(inst.value));
                    continue;
                }
                statement(inst);
            }
            body.swap(saved);
            blocks[b].code = hoist(saved);
        }
        std::string code = region(0, NONE);
        body += declarations + code;
    }

    // 输入输出结构
    std::string attribute(const Element &e, bool input, unsigned row = 0)
    {
        unsigned index = row < e.indices.size() ? e.indices[row] : (e.indices.empty() ? 0 : e.indices[0]) + row;
        bool arrays = e.system_value == 0 || e.system_value == 16; // 能占几行的：普通语义、渲染目标
        if (e.rows > 1 && (!arrays || (s.stage == STAGE_VERTEX && input))) missing("签名里一项占几行的（这种：系统值或顶点输入）");
        switch (e.system_value) {
        case 0: { // 普通的：顶点着色器的输入是顶点属性，别的按语义名字和编号连起来
            if (s.stage == STAGE_VERTEX && input) return "[[attribute(" + std::to_string(e.id) + ")]]";
            if (s.stage == STAGE_PIXEL && !input) {
                missing("像素着色器输出普通语义");
                return "";
            }
            std::string user = e.semantic;
            for (char &c : user) c = (char)toupper((unsigned char)c);
            std::string interp;
            if (s.stage == STAGE_PIXEL && input) {
                switch (e.interpolation) {
                case 1: interp = " [[flat]]"; break;
                case 4: interp = " [[center_no_perspective]]"; break;
                case 3: interp = " [[centroid_perspective]]"; break;
                case 5: interp = " [[centroid_no_perspective]]"; break;
                case 6: interp = " [[sample_perspective]]"; break;
                case 7: interp = " [[sample_no_perspective]]"; break;
                default: interp = " [[center_perspective]]"; break;
                }
            }
            return "[[user(" + user + std::to_string(index) + ")]]" + interp;
        }
        case 3: return "[[position]]";
        case 16: return "[[color(" + std::to_string(index) + ")]]";
        case 6: // 剪裁距离：数组，几个分量就几个
            if (s.stage == STAGE_VERTEX && !input) return "[[clip_distance]]";
            if (s.stage == STAGE_PIXEL && input) return "";
            break;
        case 4: if (!input && s.stage == STAGE_VERTEX) return "[[render_target_array_index]]"; break;
        case 5: if (!input && s.stage == STAGE_VERTEX) return "[[viewport_array_index]]"; break;
        case 17: if (!input && s.stage == STAGE_PIXEL) return "[[depth(any)]]"; break;
        case 18: if (!input && s.stage == STAGE_PIXEL) return "[[depth(less)]]"; break; // SV_DepthLessEqual（探针 early_less、early_greater）
        case 19: if (!input && s.stage == STAGE_PIXEL) return "[[depth(greater)]]"; break; // SV_DepthGreaterEqual
        case 14: if (!input && s.stage == STAGE_PIXEL) return "[[sample_mask]]"; break;
        default: break;
        }
        switch (e.system_value) {
        default: missing("系统值 " + std::to_string(e.system_value) + "（" + e.semantic + "）"); return "";
        }
    }
    // 像素着色器里当函数参数的系统值输入
    bool parameter_input(const Element &e)
    {
        return e.system_value == 10 || e.system_value == 12 || e.system_value == 13 || e.system_value == 14 || e.system_value == 4 || e.system_value == 5;
    }
    // 输出里不是四个分量的：深度、覆盖掩码、渲染目标层号、视口号是一个数，剪裁距离是几个数的数组
    bool scalar_output(const Element &e)
    {
        return e.system_value == 4 || e.system_value == 5 || e.system_value == 14 || e.system_value == 17 || e.system_value == 18 || e.system_value == 19;
    }
    // 先测深度的像素着色器自己写的深度不算数（探针 early_own_*），Metal 也不许两样一起写：这一项不要了
    bool ignored_output(const Element &e) { return s.early && e.system_value >= 17 && e.system_value <= 19; }
    std::string output_field(const Element &e)
    {
        if (ignored_output(e)) return "";
        std::string a = attribute(e, false), n = field("o", e.id);
        if (e.system_value == 6) {
            if (e.rows > 1) missing("剪裁距离占两行（超过 4 个）");
            return "    float " + n + " " + a + " [" + std::to_string(e.columns ? e.columns : 1) + "];\n";
        }
        if (scalar_output(e)) return std::string("    ") + (e.system_value >= 17 ? "float " : "uint ") + n + " " + a + ";\n";
        std::string rows;
        for (unsigned r = 0; r < std::max(e.rows, 1u); r++) rows += "    " + element_type(e) + "4 " + row_field("o", e, r) + " " + attribute(e, false, r) + ";\n";
        return rows;
    }

    // 翻成普通函数（拼网格着色器用）：输入输出结构不带属性；几何着色器另写带属性的顶点、图元结构和出顶点的函数
    std::string plain_fields(const char *prefix, const Element &e)
    {
        std::string n = field(prefix, e.id);
        if (e.system_value == 6) return "    float " + n + "[" + std::to_string(e.columns ? e.columns : 1) + "];\n";
        if (prefix[0] == 'o' && scalar_output(e)) return std::string("    ") + (e.system_value >= 17 ? "float " : "uint ") + n + ";\n";
        std::string rows;
        for (unsigned r = 0; r < std::max(e.rows, 1u); r++) rows += "    " + element_type(e) + "4 " + row_field(prefix, e, r) + ";\n";
        return rows;
    }
    void write_function(const std::string &program_scope, const std::vector<std::string> &resource_params, bool unsupported_params)
    {
        if (unsupported_params) missing("网格着色器里的顶点、几何着色器从描述符堆取资源或用超过 16 个采样器");
        if (thread_id || group_id || local_id || local_index || lane_index || lane_count || front_facing || sample_id || input_coverage || primitive_id)
            missing("顶点、几何着色器翻成函数时用到的这种系统值");
        bool geometry = s.stage == STAGE_GEOMETRY;
        std::string in, out;
        for (const Element &e : s.inputs) {
            if (!geometry && (e.system_value == 1 || e.system_value == 2)) continue; // 顶点号、实例号是参数
            in += plain_fields("i", e);
        }
        for (const Element &e : s.outputs) out += plain_fields("o", e);
        settle_commutes();
        std::string &o = s.msl;
        o = "namespace " + s.name_space + " {\n" + program_scope + "struct KeainieIn {\n" + in + "    uint keainie_unused;\n};\n" +
            "struct KeainieOut {\n" + out + "    uint keainie_unused;\n};\n";
        std::vector<std::string> stripped;
        for (const std::string &p : resource_params) {
            s.params.push_back(p);
            stripped.push_back(p.substr(0, p.find(" [[")));
        }
        std::string list;
        for (const std::string &p : stripped) list += ", " + p;
        if (!geometry) {
            o += "static inline KeainieOut keainie_main(KeainieIn in, uint vid, uint base_vid, uint iid, uint base_iid" + list + ")\n{\n    KeainieOut out = {};\n" + body +
                 "    return out;\n}\n}\n";
            return;
        }
        if (s.gs_input != 1 && s.gs_input != 2 && s.gs_input != 3) missing("几何着色器的这种输入图元（" + std::to_string(s.gs_input) + "）");
        if (s.gs_topology != 5) missing("几何着色器出三角形条带以外的图元（" + std::to_string(s.gs_topology) + "）");
        unsigned max_vertices = std::max(1u, s.gs_max_vertices), max_prims = std::max(1u, max_vertices > 2 ? max_vertices - 2 : 1u);
        if (max_vertices > 256) missing("几何着色器一次出超过 256 个顶点");
        // 光栅化要的顶点结构（属性照顶点着色器的输出写），层号、视口号是每个图元一个
        Stage saved = s.stage;
        s.stage = STAGE_VERTEX;
        std::string vertex, prim, to_vertex, to_prim;
        for (const Element &e : s.outputs) {
            bool per_prim = e.system_value == 4 || e.system_value == 5;
            std::string fields = output_field(e);
            (per_prim ? prim : vertex) += fields;
            std::string n = field("o", e.id);
            if (e.system_value == 6) {
                for (unsigned c = 0; c < std::max(e.columns, 1u); c++) to_vertex += "    v." + n + "[" + std::to_string(c) + "] = o." + n + "[" + std::to_string(c) + "];\n";
                continue;
            }
            for (unsigned r = 0; r < (scalar_output(e) ? 1u : std::max(e.rows, 1u)); r++) {
                std::string f = scalar_output(e) ? n : row_field("o", e, r);
                (per_prim ? to_prim : to_vertex) += "    " + std::string(per_prim ? "p." : "v.") + f + " = o." + f + ";\n";
            }
        }
        s.stage = saved;
        // 层号原样再带一份给像素着色器读（光栅化用的那个过了界会被夹成 0）
        for (const Element &e : s.outputs)
            if (e.system_value == 4) {
                prim += "    uint klayer [[user(klayer)]];\n";
                to_prim += "    p.klayer = o." + field("o", e.id) + ";\n";
                break;
            }
        o += "struct KeainieVertex {\n" + vertex + "};\n";
        o += "static inline KeainieVertex keainie_vertex(thread const KeainieOut &o)\n{\n    KeainieVertex v;\n" + to_vertex + "    return v;\n}\n";
        if (!prim.empty()) {
            o += "struct KeainiePrim {\n" + prim + "};\n";
            o += "static inline KeainiePrim keainie_prim(thread const KeainieOut &o)\n{\n    KeainiePrim p;\n" + to_prim + "    return p;\n}\n";
        }
        std::string mv = std::to_string(max_vertices), mp = std::to_string(max_prims);
        // 出顶点：按三角形条带拆成三角形，单数个三角形换前两个顶点的次序（绕向和条带一样）
        o += "constant constexpr uint KEAINIE_MAX_VERTICES = " + mv + ", KEAINIE_MAX_PRIMS = " + mp + ";\n"
             "struct KeainieEmit {\n    KeainieOut v[" + mv + "];\n    uint3 t[" + mp + "];\n    uint n, p, strip;\n};\n"
             "static inline void keainie_emit(thread KeainieEmit &em, thread const KeainieOut &o)\n{\n"
             "    if (em.n >= " + mv + "u) return;\n    em.v[em.n] = o;\n"
             "    if (++em.strip >= 3u && em.p < " + mp + "u) em.t[em.p++] = (em.strip & 1u) ? uint3(em.n - 2u, em.n - 1u, em.n) : uint3(em.n - 1u, em.n - 2u, em.n);\n"
             "    em.n++;\n}\n";
        o += "static inline void keainie_main(thread const KeainieIn *vin, uint primitive, uint gsi, thread KeainieEmit &em" + list +
             ")\n{\n    KeainieOut out = {};\n" + body + "}\n}\n";
    }

    void write()
    {
        instructions();
        body = prologue + (strict ? loosen(body) : body);
        program_scope = (strict ? "#pragma METAL fp math_mode(safe)\n#pragma METAL fp contract(off)\n" : "") + exact_functions() + program_scope;
        if (half_bits)
            program_scope += "static inline int keainie_half_bits(float v)\n{\n    half h = half(v);\n"
                             "    bool grew = (as_type<uint>(float(h)) & 0x7fffffffu) > (as_type<uint>(v) & 0x7fffffffu) && (as_type<uint>(v) & 0x7fffffffu) < 0x7f800000u;\n"
                             "    return int(as_type<ushort>(h)) - (grew ? 1 : 0);\n}\n";
        if (half_values)
            program_scope += "static inline float keainie_half_value(half h)\n{\n#pragma METAL fp math_mode(safe)\n    uint b = as_type<ushort>(h);\n"
                             "    return (b & 0x7c00u) == 0x7c00u ? as_type<float>(((b & 0x8000u) << 16) | 0x7f800000u | ((b & 0x3ffu) << 13)) : float(h);\n}\n";
        // 64 位原子的纹理当 ulong 看：读出来拆成 (低 32 位, 高 32 位, 0, 1)（D3D 的 R32G32_UINT），写的时候拼回去
        if (!wide.empty())
            program_scope += "static inline uint4 keainie_wide_read(ulong4 v) { return uint4(uint(v.x), uint(v.x >> 32), 0u, 1u); }\n"
                             "static inline ulong4 keainie_wide_write(uint4 v) { return ulong4(ulong(v.x) | (ulong(v.y) << 32)); }\n";
        for (const std::string &n : wide_candidates) {
            bool is_wide = false;
            for (const Resource &r : s.resources)
                if (resource_name(r) == n && wide.count(std::make_pair((unsigned)r.cls, r.id))) is_wide = true;
            if (is_wide)
                program_scope += "#define KREAD_" + n + "(x) keainie_wide_read(x)\n#define KWRITE_" + n + "(x) keainie_wide_write(x)\n";
            else
                program_scope += "#define KREAD_" + n + "(x) (x)\n#define KWRITE_" + n + "(x) (x)\n";
        }
        settle_commutes();
        std::string &o = s.msl;
        o = "#include <metal_stdlib>\nusing namespace metal;\n\n" + program_scope + (program_scope.empty() ? "" : "\n");
        std::vector<std::string> parameters;
        if (s.as_function && s.stage != STAGE_VERTEX && s.stage != STAGE_GEOMETRY) {
            missing("这种着色器翻成函数（" + std::to_string(s.stage) + "）");
            return;
        }
        if (!s.as_function && (s.stage == STAGE_VERTEX || s.stage == STAGE_PIXEL)) {
            std::string fields;
            for (const Element &e : s.inputs) {
                if (s.stage == STAGE_VERTEX && (e.system_value == 1 || e.system_value == 2)) continue; // 顶点号、实例号是函数参数
                if (s.stage == STAGE_PIXEL && parameter_input(e)) continue;
                if (s.stage == STAGE_PIXEL && (e.system_value == 6 || e.system_value == 7)) continue; // 剪裁、剔除距离：像素着色器读不到，读了算缺
                for (unsigned r = 0; r < std::max(e.rows, 1u); r++)
                    fields += "    " + element_type(e) + "4 " + row_field("i", e, r) + " " + attribute(e, true, r) + ";\n";
            }
            if (s.stage == STAGE_PIXEL && target_layer && s.layer_from_primitive) {
                fields += "    uint klayer [[user(klayer)]];\n";
                body = "    uint layer = in.klayer;\n" + body;
            }
            if (!fields.empty()) {
                o += "struct KeainieIn {\n" + fields + "};\n";
                parameters.push_back("KeainieIn in [[stage_in]]");
            }
            o += "struct KeainieOut {\n";
            unsigned clips = 0;
            for (const Element &e : s.outputs) {
                o += output_field(e);
                clips += e.system_value == 6;
            }
            if (clips > 1) missing("两组剪裁距离");
            o += "};\n\n";
        } else if (!s.as_function && s.stage != STAGE_COMPUTE) {
            missing("这种着色器（" + std::to_string(s.stage) + "）");
            return;
        }
        bool typed = false;
        // 直接绑不下的放进参数缓冲 kmore：第 16 个起的采样器占前面几项（按采样器号），第 9 张起的可读写纹理接在后面
        unsigned more = 0, read_write = 0;
        std::vector<std::string> more_fields;
        std::string more_locals;
        for (Resource &r : s.resources)
            if (r.cls == CLASS_SAMPLER && r.slot >= DIRECT_SAMPLERS) more = std::max(more, r.slot - DIRECT_SAMPLERS + 1);
        more_fields.assign(more, "sampler");
        for (Resource &r : s.resources) {
            r.more = -1;
            if (r.cls == CLASS_SAMPLER && r.slot >= DIRECT_SAMPLERS) {
                r.more = (int)(r.slot - DIRECT_SAMPLERS);
                more_locals += "    sampler " + resource_name(r) + " = kmore.m" + std::to_string(r.more) + ";\n";
                continue;
            }
            std::string declared = resource_parameter(r);
            if (!r.buffer && declared.find("access::read_write") != std::string::npos && ++read_write > DIRECT_READ_WRITE_TEXTURES) {
                std::string type = declared.substr(0, declared.find('>') + 1); // 「纹理类型 名字 [[texture(槽)]]」：只要类型
                r.more = (int)more_fields.size();
                more_fields.push_back(type);
                more_locals += "    " + type + " " + resource_name(r) + " = kmore.m" + std::to_string(r.more) + ";\n";
                continue;
            }
            parameters.push_back(declared);
            r.sized = r.buffer && r.cls != CLASS_CBV && sized.count(r.slot);
            typed |= r.shape == 10 || r.sized;
        }
        if (typed) parameters.push_back("constant uint *kshift [[buffer(" + std::to_string(TYPED_SHIFT_SLOT) + ")]]");
        for (const std::string &p : heap_params) parameters.push_back(p);
        o += heap_structs;
        if (!more_fields.empty()) {
            if (s.stage == STAGE_VERTEX) missing("顶点着色器用超过 16 个采样器或 8 张可读写纹理");
            if (s.as_function) missing("拼进网格着色器的着色器用超过 16 个采样器或 8 张可读写纹理");
            o += "struct KeainieMore {\n";
            for (size_t k = 0; k < more_fields.size(); k++) o += "    " + more_fields[k] + " m" + std::to_string(k) + ";\n";
            o += "};\n\n";
            parameters.push_back("constant KeainieMore &kmore [[buffer(" + std::to_string(MORE_SAMPLERS_SLOT) + ")]]");
            body = more_locals + body;
        }
        std::vector<std::string> resource_params = parameters;
        if (vertex_id) {
            parameters.push_back("uint vid [[vertex_id]]");
            parameters.push_back("uint base_vid [[base_vertex]]");
        }
        if (instance_id) {
            parameters.push_back("uint iid [[instance_id]]");
            parameters.push_back("uint base_iid [[base_instance]]");
        }
        if (thread_id) parameters.push_back("uint3 tid [[thread_position_in_grid]]");
        if (group_id) parameters.push_back("uint3 gid [[threadgroup_position_in_grid]]");
        if (local_id) parameters.push_back("uint3 ltid [[thread_position_in_threadgroup]]");
        if (local_index) parameters.push_back("uint lidx [[thread_index_in_threadgroup]]");
        if (lane_index) parameters.push_back("uint lane [[thread_index_in_simdgroup]]");
        if (lane_count) parameters.push_back("uint lanes [[threads_per_simdgroup]]");
        if (front_facing) parameters.push_back("bool front [[front_facing]]");
        if (sample_id) parameters.push_back("uint sample [[sample_id]]");
        if (primitive_id) parameters.push_back("uint primitive [[primitive_id]]");
        if (target_layer && !s.layer_from_primitive) parameters.push_back("uint layer [[render_target_array_index]]");
        if (viewport_index) parameters.push_back("uint viewport [[viewport_array_index]]");
        if (input_coverage) parameters.push_back("uint coverage [[sample_mask]]");
        std::string list;
        for (size_t i = 0; i < parameters.size(); i++) list += (i ? ",\n    " : "\n    ") + parameters[i];
        if (s.as_function) {
            write_function(program_scope, resource_params, more != 0 || !heap_params.empty());
            return;
        }
        if (s.stage == STAGE_COMPUTE) {
            o += "kernel void keainie_main(" + list + ")\n{\n" + body + "}\n";
            return;
        }
        const char *kind = s.stage == STAGE_VERTEX ? "vertex" : "fragment";
        // 没过深度测试的像素不许跑（不许写可读写资源）；测试在前，丢弃收不回写了的深度（探针 early 几行）
        if (s.early) o += "[[early_fragment_tests]]\n";
        o += std::string(kind) + " KeainieOut keainie_main(" + list + ")\n{\n    KeainieOut out = {};\n";
        o += body;
        o += "    return out;\n}\n";
    }
};

} // namespace

// ---- 4. 带几何着色器的管线拼成网格着色器 ----

namespace {

std::string kind_of(const Element &e)
{
    switch (e.component_type) {
    case 8: case 11: case 12: return "half";
    case 4: return "int";
    case 5: return "uint";
    case 1: return "bool";
    default: return "float";
    }
}
std::string fieldname(const char *prefix, const Element &e, unsigned row)
{
    return std::string(prefix) + std::to_string(e.id) + (row ? "_" + std::to_string(row) : std::string());
}
bool same_name(const std::string &a, const std::string &b)
{
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); i++)
        if (toupper((unsigned char)a[i]) != toupper((unsigned char)b[i])) return false;
    return true;
}
unsigned semantic_index(const Element &e, unsigned row)
{
    return row < e.indices.size() ? e.indices[row] : (e.indices.empty() ? 0 : e.indices[0]) + row;
}
// 顶点格式（DXGI_FORMAT）→ 从 p 读出四个分量的表达式和分量类型。w(k) 是第 k 个 4 字节，h0 是开头 2 字节，b0 是开头 1 字节；缺的分量补 (0, 0, 0, 1)
bool vertex_fetch(unsigned format, std::string &expr, std::string &kind, unsigned &bytes)
{
    switch (format) {
    case 2: case 3: case 4: bytes = 16; break;
    case 6: case 7: case 8: bytes = 12; break;
    case 10: case 11: case 12: case 13: case 14: case 16: case 17: case 18: bytes = 8; break;
    case 49: case 50: case 51: case 52: case 54: case 56: case 57: case 58: case 59: bytes = 2; break;
    case 61: case 62: case 63: case 64: bytes = 1; break;
    default: bytes = 4; break;
    }
    const std::string w0 = "kw(p, 0u)", w1 = "kw(p, 4u)", w2 = "kw(p, 8u)", w3 = "kw(p, 12u)", h0 = "kh(p)", b0 = "uint(p[0])";
    auto f = [](const std::string &w) { return "as_type<float>(" + w + ")"; };
    auto i = [](const std::string &w) { return "as_type<int>(" + w + ")"; };
    kind = "float";
    switch (format) {
    case 2: expr = "float4(" + f(w0) + ", " + f(w1) + ", " + f(w2) + ", " + f(w3) + ")"; return true;
    case 3: kind = "uint"; expr = "uint4(" + w0 + ", " + w1 + ", " + w2 + ", " + w3 + ")"; return true;
    case 4: kind = "int"; expr = "int4(" + i(w0) + ", " + i(w1) + ", " + i(w2) + ", " + i(w3) + ")"; return true;
    case 6: expr = "float4(" + f(w0) + ", " + f(w1) + ", " + f(w2) + ", 1.0f)"; return true;
    case 7: kind = "uint"; expr = "uint4(" + w0 + ", " + w1 + ", " + w2 + ", 1u)"; return true;
    case 8: kind = "int"; expr = "int4(" + i(w0) + ", " + i(w1) + ", " + i(w2) + ", 1)"; return true;
    case 10: expr = "float4(float2(as_type<half2>(" + w0 + ")), float2(as_type<half2>(" + w1 + ")))"; return true;
    case 11: expr = "float4(unpack_unorm2x16_to_float(" + w0 + "), unpack_unorm2x16_to_float(" + w1 + "))"; return true;
    case 12: kind = "uint"; expr = "uint4(" + w0 + " & 0xffffu, " + w0 + " >> 16, " + w1 + " & 0xffffu, " + w1 + " >> 16)"; return true;
    case 13: expr = "float4(unpack_snorm2x16_to_float(" + w0 + "), unpack_snorm2x16_to_float(" + w1 + "))"; return true;
    case 14: kind = "int"; expr = "int4(int2(as_type<short2>(" + w0 + ")), int2(as_type<short2>(" + w1 + ")))"; return true;
    case 16: expr = "float4(" + f(w0) + ", " + f(w1) + ", 0.0f, 1.0f)"; return true;
    case 17: kind = "uint"; expr = "uint4(" + w0 + ", " + w1 + ", 0u, 1u)"; return true;
    case 18: kind = "int"; expr = "int4(" + i(w0) + ", " + i(w1) + ", 0, 1)"; return true;
    case 24: expr = "float4(float(" + w0 + " & 1023u) / 1023.0f, float((" + w0 + " >> 10) & 1023u) / 1023.0f, float((" + w0 + " >> 20) & 1023u) / 1023.0f, float(" + w0 + " >> 30) / 3.0f)"; return true;
    case 25: kind = "uint"; expr = "uint4(" + w0 + " & 1023u, (" + w0 + " >> 10) & 1023u, (" + w0 + " >> 20) & 1023u, " + w0 + " >> 30)"; return true;
    case 26: { // 每个分量 5 位指数、尾数 6 位或 5 位，没有符号，偏置和 half 一样：左移到 half 的位置上就是同一个数
        expr = "float4(float(as_type<half>(ushort((" + w0 + " & 2047u) << 4))), float(as_type<half>(ushort(((" + w0 + " >> 11) & 2047u) << 4))), "
               "float(as_type<half>(ushort((" + w0 + " >> 22) << 5))), 1.0f)";
        return true;
    }
    case 28: expr = "unpack_unorm4x8_to_float(" + w0 + ")"; return true;
    case 30: kind = "uint"; expr = "uint4(" + w0 + " & 255u, (" + w0 + " >> 8) & 255u, (" + w0 + " >> 16) & 255u, " + w0 + " >> 24)"; return true;
    case 31: expr = "unpack_snorm4x8_to_float(" + w0 + ")"; return true;
    case 32: kind = "int"; expr = "int4(as_type<char4>(" + w0 + "))"; return true;
    case 34: expr = "float4(float2(as_type<half2>(" + w0 + ")), 0.0f, 1.0f)"; return true;
    case 35: expr = "float4(unpack_unorm2x16_to_float(" + w0 + "), 0.0f, 1.0f)"; return true;
    case 36: kind = "uint"; expr = "uint4(" + w0 + " & 0xffffu, " + w0 + " >> 16, 0u, 1u)"; return true;
    case 37: expr = "float4(unpack_snorm2x16_to_float(" + w0 + "), 0.0f, 1.0f)"; return true;
    case 38: kind = "int"; expr = "int4(int2(as_type<short2>(" + w0 + ")), 0, 1)"; return true;
    case 41: expr = "float4(" + f(w0) + ", 0.0f, 0.0f, 1.0f)"; return true;
    case 42: kind = "uint"; expr = "uint4(" + w0 + ", 0u, 0u, 1u)"; return true;
    case 43: kind = "int"; expr = "int4(" + i(w0) + ", 0, 0, 1)"; return true;
    case 49: expr = "float4(unpack_unorm4x8_to_float(" + h0 + ").xy, 0.0f, 1.0f)"; return true;
    case 50: kind = "uint"; expr = "uint4(" + h0 + " & 255u, " + h0 + " >> 8, 0u, 1u)"; return true;
    case 51: expr = "float4(unpack_snorm4x8_to_float(" + h0 + ").xy, 0.0f, 1.0f)"; return true;
    case 52: kind = "int"; expr = "int4(int2(as_type<char2>(ushort(" + h0 + "))), 0, 1)"; return true;
    case 54: expr = "float4(float(as_type<half>(ushort(" + h0 + "))), 0.0f, 0.0f, 1.0f)"; return true;
    case 56: expr = "float4(float(" + h0 + ") / 65535.0f, 0.0f, 0.0f, 1.0f)"; return true;
    case 57: kind = "uint"; expr = "uint4(" + h0 + ", 0u, 0u, 1u)"; return true;
    case 58: expr = "float4(max(float(as_type<short>(ushort(" + h0 + "))) / 32767.0f, -1.0f), 0.0f, 0.0f, 1.0f)"; return true;
    case 59: kind = "int"; expr = "int4(int(as_type<short>(ushort(" + h0 + "))), 0, 0, 1)"; return true;
    case 61: expr = "float4(float(" + b0 + ") / 255.0f, 0.0f, 0.0f, 1.0f)"; return true;
    case 62: kind = "uint"; expr = "uint4(" + b0 + ", 0u, 0u, 1u)"; return true;
    case 63: expr = "float4(max(float(as_type<char>(uchar(" + b0 + "))) / 127.0f, -1.0f), 0.0f, 0.0f, 1.0f)"; return true;
    case 64: kind = "int"; expr = "int4(int(as_type<char>(uchar(" + b0 + "))), 0, 0, 1)"; return true;
    case 87: expr = "unpack_unorm4x8_to_float(" + w0 + ").zyxw"; return true;
    default: return false;
    }
}
// 参数声明（"constant uint4 *cb0 [[buffer(0)]]"）里的名字
std::string param_name(const std::string &p)
{
    std::string head = p.substr(0, p.find(" [["));
    size_t at = head.find_last_of(" *&");
    return at == std::string::npos ? head : head.substr(at + 1);
}

} // namespace

std::string mesh_entry(const Shader &vs, const Shader &gs, const std::vector<MeshInput> &inputs, std::vector<std::string> &missing)
{
    unsigned n = gs.gs_input == 1 ? 1 : gs.gs_input == 2 ? 2 : 3;
    std::string o = "#include <metal_stdlib>\nusing namespace metal;\n\n"
                    "static inline uint kw(const device uchar *b, uint at) { return uint(b[at]) | (uint(b[at + 1]) << 8) | (uint(b[at + 2]) << 16) | (uint(b[at + 3]) << 24); }\n"
                    "static inline uint kh(const device uchar *b) { return uint(b[0]) | (uint(b[1]) << 8); }\n"
                    "struct KeainieDraw {\n    uint prims, instances, first_instance, indexed;\n    uint first, index32, strip, layers;\n    int base_vertex;\n"
                    "    uint index_offset;\n    uint index_size, viewports;\n    uint strides[" + std::to_string(MESH_VERTEX_SLOTS) + "], offsets[" + std::to_string(MESH_VERTEX_SLOTS) +
                    "];\n    uint sizes[" + std::to_string(MESH_VERTEX_SLOTS) + "];\n};\n\n";
    o += vs.msl + "\n" + gs.msl + "\n";
    // 入口的参数：两边一样的（kshift）共用，同名不同槽的几何着色器那边改名
    std::vector<std::string> params, vs_args, gs_args;
    std::set<std::string> names;
    for (const std::string &p : vs.params) {
        params.push_back(p);
        names.insert(param_name(p));
        vs_args.push_back(param_name(p));
    }
    for (const std::string &p : gs.params) {
        std::string name = param_name(p);
        bool shared = false;
        for (const std::string &q : vs.params) shared |= q == p;
        if (shared) {
            gs_args.push_back(name);
            continue;
        }
        if (names.count(name)) {
            std::string renamed = "g_" + name;
            size_t at = p.substr(0, p.find(" [[")).rfind(name);
            params.push_back(p.substr(0, at) + renamed + p.substr(at + name.size()));
            gs_args.push_back(renamed);
        } else {
            params.push_back(p);
            gs_args.push_back(name);
        }
        names.insert(name);
    }
    for (const Shader *sh : { &vs, &gs })
        for (const Resource &r : sh->resources)
            if (r.buffer && r.slot >= MESH_VERTEX_SLOT) missing.push_back("网格着色器里的顶点、几何着色器一共用超过 16 个缓冲");
    // 顶点缓冲：输入布局用到的槽
    std::set<unsigned> slots;
    std::string fetch;
    for (const Element &e : vs.inputs) {
        if (e.system_value != 0) continue;
        const MeshInput *in = nullptr;
        for (const MeshInput &m : inputs)
            if (same_name(m.semantic, e.semantic) && m.index == semantic_index(e, 0)) in = &m;
        if (!in) {
            missing.push_back("顶点着色器要的输入 " + e.semantic + " 输入布局里没有");
            continue;
        }
        if (e.rows > 1) missing.push_back("顶点输入占几行的");
        std::string expr, kind;
        unsigned bytes = 4;
        if (!vertex_fetch(in->format, expr, kind, bytes)) {
            missing.push_back("网格着色器读这种顶点格式（" + std::to_string(in->format) + "）");
            continue;
        }
        if (in->slot >= MESH_VERTEX_SLOTS) {
            missing.push_back("网格着色器读超过 12 个顶点缓冲");
            continue;
        }
        slots.insert(in->slot);
        std::string s = std::to_string(in->slot), type = kind_of(e) + "4";
        std::string which = in->per_instance ? (in->step ? "(kd.first_instance + inst / " + std::to_string(in->step) + "u)" : "kd.first_instance") : "vid";
        // 过了视图的界答 0（D3D 的输入装配：越界读到 0）
        fetch += "        {\n            uint at = " + which + " * kd.strides[" + s + "] + " + std::to_string(in->offset) + "u;\n"
                 "            const device uchar *p = kvb" + s + " + kd.offsets[" + s + "] + at;\n"
                 "            if (at + " + std::to_string(bytes) + "u <= kd.sizes[" + s + "]) in." + fieldname("i", e, 0) + " = " +
                 (kind == kind_of(e) ? expr : type + "(" + expr + ")") + ";\n        }\n";
    }
    // 顶点着色器的输出 → 几何着色器的输入：系统值按种类，别的按语义名字和编号对上
    std::string link;
    for (const Element &g : gs.inputs) {
        for (unsigned row = 0; row < std::max(g.rows, 1u); row++) {
            std::string from;
            const Element *match = nullptr;
            unsigned match_row = 0;
            for (const Element &v : vs.outputs)
                for (unsigned r = 0; r < std::max(v.rows, 1u); r++) {
                    bool same = g.system_value ? v.system_value == g.system_value
                                               : v.system_value == 0 && same_name(v.semantic, g.semantic) && semantic_index(v, r) == semantic_index(g, row);
                    if (same && !match) match = &v, match_row = r;
                }
            if (!match) continue; // 顶点着色器没给的：留 0
            if (match->system_value == 6) {
                missing.push_back("几何着色器读剪裁距离");
                continue;
            }
            bool scalar = match->system_value == 4 || match->system_value == 5;
            std::string src = "o." + (scalar ? std::string("o") + std::to_string(match->id) : fieldname("o", *match, match_row));
            std::string gt = kind_of(g) + "4", vt = kind_of(*match);
            std::string value = scalar ? gt + "(" + src + ")"
                                : vt == kind_of(g) ? src
                                : (vt != "half" && vt != "bool" && kind_of(g) != "half" && kind_of(g) != "bool") ? "as_type<" + gt + ">(" + src + ")"
                                : gt + "(" + src + ")";
            link += "        vin[k]." + fieldname("i", g, row) + " = " + value + ";\n";
        }
    }
    bool prim = gs.msl.find("struct KeainiePrim {") != std::string::npos;
    std::string mv = std::to_string(std::max(1u, gs.gs_max_vertices)), mp = std::to_string(std::max(1u, gs.gs_max_vertices > 2 ? gs.gs_max_vertices - 2 : 1u));
    o += "[[mesh]] void keainie_main(metal::mesh<kgs::KeainieVertex, " + std::string(prim ? "kgs::KeainiePrim" : "void") + ", " + mv + ", " + mp +
         ", metal::topology::triangle> m,\n    uint tg [[threadgroup_position_in_grid]],\n    constant KeainieDraw &kd [[buffer(" + std::to_string(MESH_DRAW_SLOT) +
         ")]],\n    const device uchar *kib [[buffer(" + std::to_string(MESH_INDEX_SLOT) + ")]]";
    for (unsigned s : slots) o += ",\n    const device uchar *kvb" + std::to_string(s) + " [[buffer(" + std::to_string(MESH_VERTEX_SLOT + s) + ")]]";
    for (const std::string &p : params) o += ",\n    " + p;
    std::string va, ga;
    for (const std::string &a : vs_args) va += ", " + a;
    for (const std::string &a : gs_args) ga += ", " + a;
    std::string ns = std::to_string(n), gi = std::to_string(gs.gs_instances);
    o += ")\n{\n    uint gsi = tg % " + gi + "u, rest = tg / " + gi + "u;\n    uint prim = rest % kd.prims, inst = rest / kd.prims;\n"
         "    kgs::KeainieIn vin[" + ns + "] = {};\n"
         "    for (uint k = 0; k < " + ns + "u; k++) {\n"
         "        uint seq = kd.strip ? prim + k : prim * " + ns + "u + k;\n";
    if (n == 3) o += "        if (kd.strip && (prim & 1u) && k < 2u) seq = prim + 1u - k; // 条带里单数个三角形：前两个顶点换过来，绕向和别的一样\n";
    o += "        uint vid = kd.first + seq;\n"
         "        if (kd.indexed) {\n"
         "            uint i = kd.first + seq, bytes = kd.index32 ? 4u : 2u; // 过了索引缓冲视图的界：索引当 0\n"
         "            uint index = (i + 1u) * bytes > kd.index_size ? 0u : kd.index32 ? kw(kib, kd.index_offset + i * 4u) : kh(kib + kd.index_offset + i * 2u);\n"
         "            vid = uint(int(index) + kd.base_vertex);\n"
         "        }\n"
         "        kvs::KeainieIn in = {};\n" + fetch +
         "        kvs::KeainieOut o = kvs::keainie_main(in, vid, kd.indexed ? uint(kd.base_vertex) : kd.first, kd.first_instance + inst, kd.first_instance" + va + ");\n" + link +
         "    }\n"
         "    kgs::KeainieEmit em;\n    em.n = 0;\n    em.p = 0;\n    em.strip = 0;\n"
         "    kgs::keainie_main(vin, prim, gsi, em" + ga + ");\n"
         "    m.set_primitive_count(em.p);\n"
         "    for (uint i = 0; i < em.n; i++) m.set_vertex(i, kgs::keainie_vertex(em.v[i]));\n"
         "    for (uint i = 0; i < em.p; i++) {\n"
         "        m.set_index(i * 3u, em.t[i].x);\n        m.set_index(i * 3u + 1u, em.t[i].y);\n        m.set_index(i * 3u + 2u, em.t[i].z);\n";
    if (prim) {
        // 层号、视口号过了界当 0（D3D 的规矩，探针 layers_over、layers_volume_view）。Metal 不管：写到没有的层会把 GPU 卡死
        o += "        kgs::KeainiePrim kp = kgs::keainie_prim(em.v[em.t[i].x]);\n";
        for (const Element &e : gs.outputs) {
            if (e.system_value != 4 && e.system_value != 5) continue;
            std::string f = "kp." + fieldname("o", e, 0), limit = e.system_value == 4 ? "kd.layers" : "kd.viewports";
            o += "        " + f + " = uint(" + f + ") < " + limit + " ? " + f + " : 0u;\n";
        }
        o += "        m.set_primitive(i, kp);\n";
    }
    o += "    }\n}\n";
    return o;
}

bool translate(const void *bytes, size_t size, Shader &shader, std::string &error, const Options &options)
{
    const uint8_t *file = (const uint8_t *)bytes;
    auto u32 = [&](size_t at) -> uint32_t {
        uint32_t v = 0;
        if (at + 4 <= size) memcpy(&v, file + at, 4);
        return v;
    };
    shader = Shader();
    shader.as_function = options.function;
    shader.layer_from_primitive = options.layer_from_primitive;
    shader.name_space = options.name_space;
    if (size < 32 || memcmp(file, "DXBC", 4)) {
        error = "不是 DXBC 容器";
        return false;
    }
    uint32_t parts = u32(28);
    if (32 + 4ull * parts > size) {
        error = "DXBC 的段表越界";
        return false;
    }
    for (uint32_t i = 0; i < parts; i++) {
        uint32_t at = u32(32 + 4 * i);
        if (at + 8 > size || memcmp(file + at, "DXIL", 4)) continue;
        uint32_t part_size = u32(at + 4);
        size_t header = at + 16; // 段头 8 字节，程序版本 4 字节，长度（以 4 字节计）4 字节，然后是 DXIL 头
        if (at + 8ull + part_size > size || part_size < 24) break;
        uint32_t program = u32(at + 8), offset = u32(header + 8), code_size = u32(header + 12);
        if (memcmp(file + header, "DXIL", 4) || header + offset + code_size > size || code_size < 8) {
            error = "DXIL 头不对";
            return false;
        }
        shader.stage = (Stage)(program >> 16);
        shader.major = (program >> 4) & 15;
        shader.minor = program & 15;
        const uint8_t *code = file + header + offset;
        if (memcmp(code, "BC\xC0\xDE", 4)) {
            error = "位码开头不对";
            return false;
        }
        Module module;
        Reader reader(module);
        reader.bits.data = code + 4;
        reader.bits.bytes = code_size - 4;
        while (module.error.empty() && reader.bits.at + 32 <= (code_size - 4) * 8ull) {
            if (reader.bits.read(2) != 1) break; // 顶层只有块
            unsigned id = (unsigned)reader.bits.vbr(8), width = (unsigned)reader.bits.vbr(4);
            reader.bits.align32();
            if (!reader.block(id, width)) break;
        }
        if (!module.error.empty()) {
            error = module.error;
            return false;
        }
        if (module.body_function == NONE) {
            error = "没有函数体";
            return false;
        }
        // !dx.entryPoints = !{ !{函数, 名字, 签名, 资源, 属性} }；签名 = !{输入, 输出, 补丁常量}
        auto entries = module.named.find("dx.entryPoints");
        if (entries == module.named.end() || entries->second.empty()) {
            error = "没有 dx.entryPoints";
            return false;
        }
        const std::vector<unsigned> *entry = md_node(module, entries->second[0]);
        if (!entry || entry->size() < 3) {
            error = "dx.entryPoints 不对";
            return false;
        }
        shader.entry = md_string(module, (*entry)[1]);
        if (const std::vector<unsigned> *signatures = md_node(module, (*entry)[2])) {
            if (signatures->size() > 0) read_elements(module, (*signatures)[0], shader.inputs);
            if (signatures->size() > 1) read_elements(module, (*signatures)[1], shader.outputs);
        }
        if (entry->size() > 3) read_resources(module, (*entry)[3], shader.resources);
        for (Resource &r : shader.resources)
            r.slot += r.cls == CLASS_SAMPLER ? options.first_sampler : r.buffer ? options.first_buffer : options.first_texture;
        // 属性是一串 [标签, 值]：标签 4 是计算着色器一组几个线程
        if (const std::vector<unsigned> *properties = entry->size() > 4 ? md_node(module, (*entry)[4]) : nullptr)
            for (size_t k = 0; k + 1 < properties->size(); k += 2) {
                uint64_t tag = md_int(module, (*properties)[k]);
                const std::vector<unsigned> *list = md_node(module, (*properties)[k + 1]);
                // 着色器标志（kDxilShaderFlagsTag，公开的 DXIL.rst「Shader Flags」）：第 3 位是 [earlydepthstencil]
                if (tag == 0) shader.early = shader.stage == STAGE_PIXEL && (md_int(module, (*properties)[k + 1]) & 8);
                if (tag == 4 && list)
                    for (size_t d = 0; d < 3 && d < list->size(); d++) shader.threads[d] = (unsigned)md_int(module, (*list)[d]);
                // 几何着色器（kDxilGSStateTag）：输入图元、最多几个顶点、用到哪几路输出、出的拓扑、实例数
                if (tag == 1 && list && list->size() >= 5) {
                    shader.gs_input = (unsigned)md_int(module, (*list)[0]);
                    shader.gs_max_vertices = (unsigned)md_int(module, (*list)[1]);
                    shader.gs_topology = (unsigned)md_int(module, (*list)[3]);
                    shader.gs_instances = std::max(1u, (unsigned)md_int(module, (*list)[4]));
                    if (md_int(module, (*list)[2]) != 1) shader.missing.push_back("几何着色器往第 0 路以外的流输出");
                }
            }
        Shader before = shader;
        Writer writer(module, shader, options);
        writer.write();
        if (!writer.want_depth.empty()) { // 有纹理被比较采样：标成深度纹理，从头重翻（这种着色器才翻两遍）
            std::set<unsigned> depth = writer.want_depth;
            shader = before;
            for (unsigned i : depth)
                if (i < shader.resources.size()) shader.resources[i].depth = true;
            Writer again(module, shader, options);
            again.write();
        }
        return true;
    }
    error = "没有 DXIL 段";
    return false;
}

} // namespace kdxil
