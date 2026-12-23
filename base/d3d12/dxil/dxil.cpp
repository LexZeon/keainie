// SPDX-License-Identifier: MIT
// DXIL → Metal 着色语言。分三层：
//   1. 位流（Bits）：LLVM 位码的基本读法——按位从低到高读、变长整数、块、缩写（「LLVM Bitcode File Format」）；
//   2. 模块（Module）：类型表、全局值和函数、常量、元数据、函数体里的指令，值按 LLVM 的编号规则排好；
//   3. 写 Metal（Writer）：认出 dx.op 的调用（DXIL 说明里的操作码表）和普通指令，一条条写成 Metal 着色语言。
// 现在只会直线代码（一个基本块）、读输入写输出、四则运算和类型转换；别的都记进 missing，不出错误的代码。
#include "dxil.h"
#include "tess.h"

#include <algorithm>
#include <array>
#include <cstdio>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <set>
#include <unordered_map>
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
        if (width > 64) fail = true;
        for (unsigned i = 0; i < width && !fail; i++) {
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
        if (width < 2 || width > 32) fail = true;
        while (!fail) {
            uint64_t piece = read(width);
            value |= (piece & ((1ull << (width - 1)) - 1)) << shift;
            if (!(piece & (1ull << (width - 1)))) break;
            shift += width - 1;
            if (shift > 63) fail = true;
        }
        return value;
    }
    // 接着有几个：一个至少占一位，比剩下的位数还多就是坏的（字面量、0 位的元素不占位，也照这个限）
    uint64_t count(unsigned width)
    {
        const uint64_t n = vbr(width);
        if (n > bytes * 8 - std::min(at, bytes * 8)) fail = true;
        return fail ? 0 : n;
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
    unsigned deep = 0; // 套了几层：写类型、写常量的都一层层往下走，太深会把栈用光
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
// 一条指令用到的值编号：取过了头的答 NONE，写的时候会报「坏的值编号」（参数个数是着色器自己说的，不能信）
struct Args : std::vector<unsigned> {
    using std::vector<unsigned>::vector;
    Args() = default;
    Args(std::vector<unsigned> list) : std::vector<unsigned>(std::move(list)) {}
    unsigned operator[](size_t i) const { return i < size() ? data()[i] : NONE; }
};
struct Inst {
    unsigned code = 0;     // 位码里的指令号（FUNC_CODE_INST_*）
    unsigned type = NONE;  // 结果的类型；没结果是 NONE
    unsigned value = NONE; // 结果的值编号
    unsigned callee = NONE;
    unsigned opcode = 0;   // 四则运算、类型转换、比较的子号
    Args args;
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
    unsigned keep = 0; // 读第几个函数体：平常就一个，外壳着色器有两个（一个控制点的、整块面的），一回读一个
    uint64_t spread = 0; // 照缩写展开出来的数一共几个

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
            uint64_t n = bits.count(6);
            for (uint64_t i = 0; i < n && !bits.fail; i++) ops.push_back(bits.vbr(6));
            return;
        }
        std::vector<uint64_t> all;
        for (size_t i = 0; i < abbrev->size() && !bits.fail; i++) {
            const Op &op = (*abbrev)[i];
            if (!op.literal && op.encoding == 3) {
                uint64_t n = bits.count(6);
                if (i + 1 >= abbrev->size()) {
                    bits.fail = true;
                    break;
                }
                const Op &element = (*abbrev)[++i];
                for (uint64_t k = 0; k < n && !bits.fail; k++) all.push_back(scalar(element));
            } else if (!op.literal && op.encoding == 5) {
                uint64_t n = bits.count(6);
                bits.align32();
                for (uint64_t k = 0; k < n && !bits.fail; k++) all.push_back(bits.read(8));
                bits.align32();
            } else {
                all.push_back(scalar(op));
            }
        }
        // 缩写里写死的数、0 位的元素不占位：几千字节能展开成几个 GB。平常的一个数怎么也占一位
        if ((spread += all.size()) > bits.bytes * 8) bits.fail = true;
        code = all.empty() ? 0 : (unsigned)all[0];
        if (!all.empty()) ops.assign(all.begin() + 1, all.end());
    }
    Abbrev define_abbrev()
    {
        Abbrev abbrev;
        uint64_t n = bits.count(5);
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
        if (t.kind == TypeKind::Array || t.kind == TypeKind::Vector || t.kind == TypeKind::Struct)
            for (unsigned e : t.elems) {
                if (e >= m.types.size()) {
                    m.fail("类型套着自己，或者排在后面");
                    return;
                }
                t.deep = std::max(t.deep, m.types[e].deep + 1);
            }
        if (t.deep > 64) {
            m.fail("类型套得太深");
            return;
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
                const size_t which = ct && ct->kind == TypeKind::Struct ? (size_t)ops[slot] : 0;
                if (!ct || which >= ct->elems.size()) return m.fail("EXTRACTVAL 类型不对");
                cur = ct->elems[which];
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

    // 除了 PHI，一个值不许绕回来用到自己（合法的里面，算它的总排在用它的前头）：后面顺着往上找来历的都靠这个停下来
    bool circular() const
    {
        std::vector<char> state(m.body.size(), 0); // 1 正在看，2 看完了
        std::vector<std::pair<size_t, size_t>> open;
        for (size_t i = 0; i < m.body.size(); i++) {
            if (!state[i]) open.push_back({ i, 0 }), state[i] = 1;
            while (!open.empty()) {
                const Inst &inst = m.body[open.back().first];
                if (inst.code == 16 || open.back().second >= inst.args.size()) {
                    state[open.back().first] = 2;
                    open.pop_back();
                    continue;
                }
                const unsigned arg = inst.args[open.back().second++];
                if (arg >= m.values.size() || m.values[arg].kind != Value::Instruction) continue;
                const size_t from = m.values[arg].index;
                if (state[from] == 1) return true;
                if (!state[from]) open.push_back({ from, 0 }), state[from] = 1;
            }
        }
        return false;
    }

    // ---- 块 ----

    unsigned depth = 0;
    bool block(unsigned id, unsigned width)
    {
        if (++depth > 16) return m.fail("位码的块套了十几层"); // 平常最多四层
        uint64_t words = bits.read(32);
        size_t end = bits.at + words * 32;
        std::vector<Abbrev> abbrevs = info[id];
        unsigned info_target = 0;
        std::string pending_name;
        size_t values_before_function = 0;
        if (id == 12) { // 函数体：参数先占编号
            if (function_cursor >= with_body.size()) return m.fail("函数体比函数多");
            if (function_cursor++ != keep) {
                bits.at = end;
                depth--;
                return true;
            }
            m.body_function = with_body[keep];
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
        (void)values_before_function; // 函数结束后值表不用收：一回只读一个函数体
        depth--;
        if (id == 12 && circular()) return m.fail("有个值绕回来用到自己");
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
            case CLASS_UAV: r.shape = (unsigned)md_int(m, (*f)[6]), r.shared = md_int(m, (*f)[7]) & 1; extra = f->size() > 10 ? (*f)[10] : NONE; break;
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
}
// Metal 里的号：缓冲、纹理、采样器各自从 0 数（缓冲的 16 号起留给顶点缓冲，见 ../kgpu.h），两个着色器拼在一起的从 options.first_* 数起
// 资源数组自己不占号（有号也不看）：用常量下标点到的那几个各要一个（Writer::element_of），按算出来的下标挑的从表里读
void number_resources(std::vector<Resource> &list, const Options &options)
{
    unsigned buffers = options.first_buffer, textures = options.first_texture, samplers = options.first_sampler;
    for (Resource &r : list)
        if (r.single()) r.slot = r.cls == CLASS_SAMPLER ? samplers++ : r.buffer ? buffers++ : textures++;
}

// ---- 3. 写 Metal ----

// 剪裁距离：Metal 一个着色器只有一个数组，程序的几组（SV_ClipDistance0、1，一组最多 4 个）在里面挨着放。这一组有几个、从第几个起
unsigned clip_count(const Element &e) { return e.system_value == 6 ? std::max(e.rows, 1u) * std::max(e.columns, 1u) : 0; }
unsigned clip_place(const Shader &s, const Element &which)
{
    unsigned at = 0;
    for (const Element &e : s.outputs) {
        if (e.id == which.id) break;
        at += clip_count(e);
    }
    return at;
}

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
    std::string texel4(const Resource &r, const std::string &x)
    {
        if (!r.depth) return x;
        const std::string four = "float4(" + x + ", 0.0f, 0.0f, 1.0f)", elem = component(r.element); // 深度纹理读出来总是单精度，声明的可能是 min16float
        return elem == "float" ? four : elem + "4(" + four + ")";
    }
    bool half_bits = false; // 用到单精度转半精度的位
    bool half_values = false; // 用到半精度转单精度、NaN 的位要留着的
    bool vertex_id = false, instance_id = false, thread_id = false, group_id = false, local_id = false, local_index = false;
    std::set<std::pair<unsigned, unsigned>> wide; // 做 64 位原子的纹理（类、编号）：声明成 ulong 纹理
    std::vector<std::pair<unsigned, std::string>> peeks;    // 从可读写资源里读出来的值、读的是哪一格（资源名和坐标的值号），算 commutes 用
    std::vector<std::pair<const Inst *, std::string>> puts; // 往可读写资源里做的原子操作、做在哪一格
    int place = 0; // 像素着色器读的位置：1 是带 sample 的，2 是带 centroid 的
    bool drops = false, sad = false, sample_places = false; // 有丢弃；用到 msad、问多重采样纹理的采样点在哪
    bool cover = false;       // 用到覆盖掩码（kcover：D3D 的，和管线的 SampleMask 与过）
    bool puts_guarded = false, atomics = false; // 多重采样的像素着色器往可读写资源里写过、做过原子操作（见 guarded）
    bool atomics_ahead = false, samples_ahead = false; // 翻之前先看一遍：里面有没有原子操作、是不是一个采样点跑一回（见 counts_turns）
    bool cover_asked = false, turns = false, wide_waves = false; // 程序自己读了覆盖；用到 keainie_first；有 64 位的波操作
    std::set<unsigned> pulled_inputs;           // 要在别的位置上算插值的输入（EvaluateAttribute 那几样）：声明成 interpolant，平常的读在函数开头按它本来的位置算好
    std::string place_field;
    bool lane_index = false, lane_count = false, front_facing = false, sample_id = false, primitive_id = false, input_coverage = false, target_layer = false, viewport_index = false;
    std::map<unsigned, std::string> pointers; // 指针值 → 能读能写的表达式（g3[i]、a5[2][j]）
    std::set<unsigned> globals_done;
    std::set<unsigned> recast; // 换过类型的指针
    std::map<unsigned, unsigned> recast_from; // 换过类型的指针 → 换之前的那个指针
    std::map<unsigned, unsigned> real_type;   // 落在换过类型的指针上的：那块地方真正的类型（读写时按它转）
    std::string program_scope, prologue; // 程序级的常量表；函数开头的共享内存、局部数组
    // 整块从常量缓冲抄来的局部数组：不建，读的时候直接去常量缓冲拿（见 find_copies）
    struct Copy {
        unsigned handle = NONE;            // 哪块常量缓冲（句柄的值编号）
        unsigned source = NONE;            // 这个句柄最初是哪一步取来的
        unsigned turn = NONE;              // 圈里数第几转的那个 PHI
        unsigned stride = 1, step = 0;     // 圈里每转一次抄几格、往后挪几行
        unsigned row = 0, column = 0;      // 第 0 格在第几行、第几个分量
        uint64_t count = 0;                // 数组几格
    };
    std::map<unsigned, Copy> copies;       // 数组 → 怎么抄的
    std::map<unsigned, unsigned> copy_of;  // 指到里面的指针 → 哪个数组
    std::set<unsigned> copy_read;          // 其中拿来读的
    // 开头就逐格填好常数的局部数组：填的数直接写进初值（见 find_tables）
    struct Table {
        std::map<uint64_t, unsigned> cells; // 第几格 → 填的常数（值编号），没填的是 0
        uint64_t count = 0;
        bool fixed = true;                  // 填完以后再没人写：整张是常量，不占线程的栈
    };
    std::map<unsigned, Table> tables; // 数组 → 填了什么
    std::set<const Inst *> laid;      // 已经写进初值的那些写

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
    std::string loosen(const std::string &code) const
    {
        std::string out, run;
        auto flush = [&] {
            if (!run.empty()) out += std::string("{\n#pragma METAL fp math_mode(") + (s.keeps_nan ? "relaxed" : "fast") + ")\n#pragma METAL fp contract(fast)\n" + run + "}\n";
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
    // 外壳、域着色器读控制点、整块面的数（结构见 packed_fields）
    void pull(const Inst &inst, const std::string &where, const char *prefix, const Element &e, uint64_t row, unsigned row_value, const std::string &col)
    {
        const std::string from = (row != NONE ? where + row_field(prefix, e, row) : row_pick(prefix, e, row, name(row_value), where.c_str())) + "[" + col + "]";
        body += "    " + type_name(inst.type) + " " + name(inst.value) + " = " + type_name(inst.type) + "(" + from + ");\n";
    }
    std::string control_point(unsigned value, unsigned count) // 第几个控制点：算出来的夹在有的里面，别读到别处去
    {
        const uint64_t known = int_constant(value);
        const std::string last = std::to_string(count ? count - 1 : 0) + "u";
        return known != NONE ? std::to_string(std::min<uint64_t>(known, count ? count - 1 : 0)) + "u" : "min(" + word(value) + ", " + last + ")";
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
        return prefix[r.cls] + std::to_string(r.id) + (r.part ? "_" + std::to_string(r.lower) : "") + (r.counter ? "_counter" : "");
    }
    // Metal 的绑定上没有的数（FactKind）：绑上的经 kfacts 数组，第一次用到时排一格；堆里的在描述符那一格里
    std::string fact(size_t i, FactKind kind)
    {
        for (const Fact &f : s.resources[i].facts)
            if (f.kind == kind) return "kfacts[" + std::to_string(f.place) + "]";
        const unsigned place = options.first_fact + s.facts++;
        if (place >= MAX_FACTS) missing("着色器要的资源太多（kfacts 放不下）");
        s.resources[i].facts.push_back({ kind, place });
        return "kfacts[" + std::to_string(place) + "]";
    }
    std::string fact(const Resource &r, FactKind kind) { return fact((size_t)(&r - s.resources.data()), kind); }
    // 类型缓冲看几个元素
    std::string typed_count(const Resource &r) { return r.heap.empty() ? fact(r, FACT_COUNT) : "(" + r.heap + ".size >> (" + r.heap + ".meta >> 24))"; }
    // 类型缓冲的第 i 个元素在 Metal 视图里是第几个。视图盖着整块缓冲，过了 D3D12 视图的界要自己拦：换成 2 的 28 次方减 1，
    // Metal 的视图最多就这么宽，一定在外面，读到 0、写不进去（和真 Windows 一样，探针 typed_edge）
    std::string typed_at(const Resource &r, const std::string &i)
    {
        const std::string first = r.heap.empty() ? fact(r, FACT_FIRST)
                                                 : "(uint(" + r.heap + ".offset >> (" + r.heap + ".meta >> 24)) & " + std::to_string(TYPED_WINDOW - 1) + "u)";
        return "(" + i + " < " + typed_count(r) + " ? " + i + " + " + first + " : " + std::to_string(TYPED_WINDOW * 2 - 1) + "u)";
    }
    std::string buffer_bytes(const Resource &r) { return r.heap.empty() ? fact(r, FACT_BYTES) : r.heap + ".size"; }
    std::string bias_of(const Resource &smp) { return "as_type<float>(" + (smp.heap.empty() ? fact(smp, FACT_BIAS) : smp.heap + ".size") + ")"; }
    // 自动挑细节层的采样后面接的那一项：采样器自己的偏移，加上着色器另给的
    std::string biased(const Resource &smp, const std::string &more)
    {
        const std::string bias = bias_of(smp) + (more.empty() ? "" : " + " + more);
        return s.stage == STAGE_PIXEL ? ", bias(" + bias + ")" : ", level(" + bias + ")"; // 像素着色器以外没有导数，从第 0 级算
    }
    // 比较值：定点的深度先夹到 0 到 1。我们把 24 位的深度存成 32 位小数，显卡不会替我们夹
    std::string against(const Resource &r, const std::string &value)
    {
        if (r.heap.empty()) return "(" + fact(r, FACT_UNORM) + " != 0u ? saturate(" + value + ") : " + value + ")";
        const std::string format = "((" + r.heap + ".meta >> 8) & 255u)"; // DXGI_FORMAT：R24_UNORM_X8、R16_UNORM
        return "(" + format + " == 46u || " + format + " == 56u ? saturate(" + value + ") : " + value + ")";
    }
    // 无绑定：从堆里取的资源按样子归到一种视角（一个结构、一个缓冲槽）
    std::deque<Resource> heap_resources;
    std::map<unsigned, std::pair<std::string, bool>> heap_index; // CreateHandleFromHeap 的值 → {下标, 是采样器堆}
    std::map<unsigned, unsigned> heap_handles;                   // AnnotateHandle 的值 → heap_resources 里第几个
    std::map<std::string, std::pair<std::string, unsigned>> heap_view_of; // 成员的 Metal 写法 → {视角名, 槽}
    std::string heap_structs;
    // array：数组形状的纹理。格子里头 8 个字节是单张的样子，数组的样子在后 8 个（kgpu.h 的 kgpu_descriptor）
    std::string heap_view(const std::string &member, bool samplers, bool array = false)
    {
        auto at = heap_view_of.find(member);
        if (at != heap_view_of.end()) return at->second.first;
        std::string view = "kh" + std::to_string(heap_view_of.size());
        heap_view_of[member] = { view, 0 };
        heap_structs += "struct K" + view + " {\n    " + (array ? "ulong single;\n    " : "") + member + ";\n" + (array ? "" : "    ulong offset;\n") + "    ulong object;\n    uint size;\n    uint meta;\n};\n";
        s.heap_views.push_back({ 0, samplers }); // 槽最后定（place_heap_views）：翻的时候还会添缓冲
        return view;
    }
    std::vector<std::string> heap_params;
    // 视角接在着色器自己的缓冲后面
    void place_heap_views()
    {
        if (s.heap_views.empty()) return;
        if (s.as_function) missing("网格着色器里的顶点、几何、外壳、域着色器从描述符堆里取资源");
        unsigned slot = options.first_buffer;
        for (const Resource &r : s.resources)
            if (r.buffer && r.single()) slot = std::max(slot, r.slot + 1);
        for (size_t i = 0; i < s.heap_views.size(); i++, slot++) {
            if (slot >= (s.stage == STAGE_VERTEX ? HEAP_SLOT_VERTEX_END : HEAP_SLOT_END)) return missing("缓冲加上无绑定资源的几种样子，缓冲槽不够");
            s.heap_views[i].slot = slot;
            heap_params.push_back("constant Kkh" + std::to_string(i) + " *kh" + std::to_string(i) + " [[buffer(" + std::to_string(slot) + ")]]");
        }
    }
    // 拿来和一个值比的（SampleCmp 那几样）：要声明成深度纹理
    bool compared(unsigned handle) const
    {
        for (const Inst &inst : m.body) {
            if (inst.code != 34 || inst.args.size() < 2 || inst.args[1] != handle) continue;
            const uint64_t op = int_constant(inst.args[0]);
            if (op == 64 || op == 65 || op == 74) return true;
        }
        return false;
    }
    // 经描述符格子取的一个资源：cell 是 Metal 里算出来的「堆里第几格」
    void from_cell(unsigned value, Resource r, const std::string &cell)
    {
        r.part = false;
        r.depth = r.cls == CLASS_SRV && !r.buffer && compared(value);
        std::string member;
        if (r.cls == CLASS_SAMPLER) member = "sampler s";
        else if (r.cls == CLASS_CBV) member = "constant uint4 *p";
        else if (r.buffer) {
            member = r.cls != CLASS_UAV ? "constant uint *p" : r.shared ? "device coherent(device) uint *p" : "device uint *p";
            if (r.shared) s.msl_version = std::max(s.msl_version, 32u);
        }
        else {
            r.heap = "?"; // 堆里的：同一种视角几处共用，可读写的一律按可读写声明（不判断只写）
            coherent_cell = coherent_handles.count(value), wide_cell = wide_handles.count(value);
            std::string declared = resource_parameter(r); // 「纹理类型 名字 [[texture(槽)]]」：只要类型
            coherent_cell = wide_cell = false;
            member = declared.substr(0, declared.find('>') + 1) + " t";
        }
        r.heap = heap_view(member, r.cls == CLASS_SAMPLER, !r.buffer && r.cls != CLASS_SAMPLER && r.shape >= 6 && r.shape <= 9) + "[" + cell + "]";
        r.facts.clear();
        if (counting.count(value)) counted_cells.insert(r.heap);
        if (wide_handles.count(value)) wide_cells.insert(r.heap);
        heap_handles[value] = (unsigned)heap_resources.size();
        heap_resources.push_back(r);
    }
    std::set<unsigned> depth_wanted;         // 重翻的那一遍：哪几个要按深度纹理声明（翻的时候添的那几个，下标和头一遍一样）
    // CreateHandle、CreateHandleFromBinding 点的是哪一个。下标是寄存器号（文档 DXIL.rst「Resource handles」：起始寄存器加数组下标）
    void element_of(const Inst &inst, size_t i, unsigned index_value)
    {
        const uint64_t index = int_constant(index_value);
        if (counting.count(inst.value) && s.resources[i].cls == CLASS_UAV) counted.insert(s.resources[i].id);
        if (s.resources[i].single()) { // 只有一个的：下标怎么算出来的都只能是它
            handles[inst.value] = (unsigned)i;
            return;
        }
        if (index != NONE) { // 常量下标：当单独的一个绑上（顶点着色器、静态采样器都行，也不用整排常驻）
            const Resource whole = s.resources[i];
            for (size_t k = 0; k < s.resources.size(); k++) {
                const Resource &r = s.resources[k];
                if (r.part && r.cls == whole.cls && r.id == whole.id && r.lower == (unsigned)index && !r.counter) {
                    handles[inst.value] = (unsigned)k;
                    return;
                }
            }
            Resource one = whole;
            one.part = true, one.picked = false, one.facts.clear(), one.count = 1, one.lower = (unsigned)index;
            one.slot = next_slot(one);
            one.depth = depth_wanted.count((unsigned)s.resources.size()) != 0;
            handles[inst.value] = (unsigned)s.resources.size();
            s.resources.push_back(one);
            return;
        }
        s.resources[i].picked = true;
        const std::string start = fact(i, FACT_START);
        const Resource &r = s.resources[i];
        from_cell(inst.value, r, start + " + (" + word(index_value) + " - " + std::to_string(r.lower) + "u)");
    }
    // 这个缓冲带的计数器：绑的时候另占一个缓冲槽。答它是 s.resources 的第几个
    size_t counter_of(size_t i)
    {
        const Resource whole = s.resources[i];
        for (size_t k = 0; k < s.resources.size(); k++) {
            const Resource &r = s.resources[k];
            if (r.counter && r.id == whole.id && r.part == whole.part && r.lower == whole.lower) return k;
        }
        Resource one = whole;
        one.counter = true, one.facts.clear();
        one.slot = next_slot(one);
        s.resources.push_back(one);
        return s.resources.size() - 1;
    }
    // 带计数器的缓冲：下标是计数器给的，添满了、取空了就在视图外面，程序拦不住（「满了就丢」是平常的写法）。
    // 过界的写丢掉、读答 0（探针 usual_append_full、usual_consume_over）。别的缓冲还不查（BACKLOG B125）
    std::set<unsigned> counting;       // 拿去动计数器的句柄（值的编号）
    std::set<unsigned> counted;        // 动过计数器的可读写缓冲（Resource::id），和从堆里取的（Resource::heap）
    std::set<std::string> counted_cells;
    std::string inside(const Resource &r, unsigned index)
    {
        if (r.shape != 12 || !r.stride || !(r.heap.empty() ? r.cls == CLASS_UAV && counted.count(r.id) : counted_cells.count(r.heap))) return "";
        return word(index) + " < " + buffer_bytes(r) + " / " + std::to_string(r.stride) + "u";
    }
    unsigned next_slot(const Resource &like) const
    {
        unsigned slot = like.cls == CLASS_SAMPLER ? options.first_sampler : like.buffer ? options.first_buffer : options.first_texture;
        for (const Resource &r : s.resources)
            if (r.single() && (r.cls == CLASS_SAMPLER) == (like.cls == CLASS_SAMPLER) && r.buffer == like.buffer) slot = std::max(slot, r.slot + 1);
        return slot;
    }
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
        if (r.counter) return "device atomic_uint *" + n + " [[buffer(" + slot + ")]]";
        if (r.shared) s.msl_version = std::max(s.msl_version, 32u); // coherent、memory_coherence_device 都是 3.2 起才有
        if (r.buffer) return std::string(r.cls != CLASS_UAV ? "constant uint *" : r.shared ? "device coherent(device) uint *" : "device uint *") + n + " [[buffer(" + slot + ")]]";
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
        const bool is_wide = r.heap.empty() ? wide.count(std::make_pair((unsigned)r.cls, r.id)) != 0 : wide_cell; // 描述符格子里的看这个句柄自己做不做 64 位原子
        std::string elem = is_wide ? "ulong" : component(r.element); // 64 位原子的纹理（RG32Uint）当 ulong 看
        if (r.shared || coherent.count(n) || (coherent_cell && r.heap == "?")) access += ", memory_coherence_device", s.msl_version = std::max(s.msl_version, 32u); // 3.2 起才有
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
    // 跨道读值的函数（simd_shuffle、simd_broadcast_first、quad_shuffle_xor）不收 bool、不收 64 位的：转成 uint、uint2 读完再转回来
    std::string lanes_of(unsigned type, const std::string &call, const std::string &value, const std::string &rest)
    {
        if (type_name(type) == "bool") return "bool(" + call + "uint(" + value + ")" + rest + ")";
        if (type_name(type) == "long") return "as_type<long>(" + call + "as_type<uint2>(" + value + ")" + rest + ")";
        return call + value + rest;
    }
    // 做 64 位原子的纹理要声明成 ulong（RG32Uint 当一个 ulong），读出来拆开、写进去拼上。直接绑的不知道后面有没有 64 位原子，经宏，最后再定；
    // 从描述符格子里取的，同一格能按两种样子看，各个句柄自己定（wide_handles）
    std::set<std::string> wide_candidates;
    std::set<unsigned> wide_handles;    // 拿去做 64 位原子的句柄（值的编号）
    std::set<std::string> wide_cells;   // 其中从描述符格子里取的（Resource::heap）
    bool wide_cell = false;             // 正在写的这个格子当 ulong 看
    bool loads_wide = false;            // 用到 keainie_load64
    // 有哪个可读写资源写明了全局一致：写的别的组要看得到。光声明成 coherent 不够，Metal 还要隔设备一级的栅栏才有先后；
    // D3D 的程序常常不写，只靠原子数一下「我是第几个到的」，所以等齐以后、每次原子的前后都隔
    bool shared_far = false;
    void far_fence()
    {
        if (!shared_far) return;
        body += "    atomic_thread_fence(mem_flags::mem_device | mem_flags::mem_texture, memory_order_seq_cst, thread_scope_device);\n";
        s.msl_version = std::max(s.msl_version, 32u);
    }
    void find_shared()
    {
        for (const Resource &r : s.resources) shared_far |= r.shared;
        for (const Inst &inst : m.body) { // 从描述符堆里取的，样子在 AnnotateHandle 上
            const Constant *props = inst.code == 34 && inst.args.size() > 2 && int_constant(inst.args[0]) == 216 ? m.constant(inst.args[2]) : nullptr;
            if (props && props->kind == Constant::Aggregate && !props->elems.empty()) shared_far |= (int_constant((unsigned)props->elems[0]) & 0x5000) == 0x5000;
        }
    }
    void find_wide_handles()
    {
        for (const Inst &inst : m.body)
            if (inst.code == 34 && inst.args.size() > 1 && int_constant(inst.args[0]) == 78 && type_name(inst.type) == "long") wide_handles.insert(inst.args[1]);
        if (wide_handles.empty()) return;
        for (const Inst &inst : m.body) // 标样子以前的那个句柄也算，免得同一格白占两个槽
            if (inst.code == 34 && inst.args.size() > 1 && int_constant(inst.args[0]) == 216 && wide_handles.count(inst.value)) wide_handles.insert(inst.args[1]);
    }
    std::string through_wide(const Resource &r, const char *way, const std::string &value) // way 是 READ、WRITE
    {
        if (r.cls != CLASS_UAV || r.buffer || component(r.element) != "uint") return value;
        const bool reading = way[0] == 'R';
        if (!r.heap.empty()) return wide_cells.count(r.heap) ? std::string(reading ? "keainie_wide_read(" : "keainie_wide_write(") + value + ")" : value;
        wide_candidates.insert(resource_name(r));
        return std::string("K") + way + "_" + resource_name(r) + "(" + value + ")";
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
    // 可写缓冲的这一次读在循环里，圈里也对它做原子的（「读出来、改、换成了吗，没换成再读」）：平常的读苹果的编译器只读一回、挪到循环外面，就永远换不成
    // （探针 mask_retry、usual_again）。纹理的见 find_stale、land
    std::set<unsigned> rereads, polls; // polls：在循环里，别的圈也可能读过这一格的读，不管读的是什么
    bool read_again(unsigned value, const Resource &r) const { return r.cls == CLASS_UAV && rereads.count(value); }
    // 写明全局一致的，圈里反复读是在等别的组写：每次读以前隔一道设备一级的栅栏。不隔的话读到的一直是自己那颗核心缓存里的旧数，原子的读、volatile 的读都一样
    // （native.mm 的 far_poll：传二十下球，不隔十回里 0 回传得满，隔了 10 回）
    bool waited(unsigned value, const Resource &r) const { return r.cls == CLASS_UAV && r.shared && polls.count(value); }
    bool wide_atomics = false; // 有 64 位的原子：64 位的读要一次读完。分两次读，别的线程的取大能插进来，读到新的高半截加旧的低半截（探针 last_own_turns_tear）
    static std::string plain(const Resource &r) { return r.cls != CLASS_UAV ? "constant" : r.shared ? "device coherent(device)" : "device"; } // 换个样子读写时指针在哪个地址空间
    void buffer_load(unsigned value, const Resource &r, const std::string &base, unsigned words, const std::string &only)
    {
        std::string v = name(value);
        unsigned mask = pulled.count(value) ? pulled[value] : 0, first = 0, last = 3;
        if (!mask) return; // 一个都没用
        if (waited(value, r)) body += "    atomic_thread_fence(mem_flags::mem_device, memory_order_seq_cst, thread_scope_device);\n";
        while (!(mask & (1u << first))) first++;
        while (!(mask & (1u << last))) last--;
        Aggregate a = { v, "uint", resource_name(r), v, {}, words, r.cls != CLASS_UAV };
        if (words != 1) {
            if (!only.empty()) missing("带计数器的缓冲里读 64 位的数");
            if (a.constant) body += "    uint " + v + " = " + base + ";\n"; // 只读的取分量时再读；可写的当场读：读和取分量之间可能写过（探针 last_wide）
            for (unsigned k = first; k <= last && !a.constant; k++)
                if (mask & (1u << k)) {
                    const std::string at = "&" + a.buffer + "[" + base + " + " + std::to_string(2 * k) + "]";
                    const bool whole = r.cls == CLASS_UAV && (wide_atomics || read_again(value, r));
                    loads_wide |= whole;
                    body += "    uint2 " + v + "_" + std::to_string(k) + " = " +
                            (whole ? "keainie_load64((device uint *)" + at + ")" : "uint2(*(const " + plain(r) + " packed_uint2 *)" + at + ")") + ";\n";
                }
            aggregates[value] = a;
            return;
        }
        a.first = first, a.count = last - first + 1;
        std::string at = base + (first ? " + " + std::to_string(first) : std::string());
        const std::string n = std::to_string(a.count), pick = only.empty() ? "" : only + " ? ";
        if (read_again(value, r)) {
            std::string list;
            for (unsigned k = 0; k < a.count; k++) list += std::string(k ? ", " : "") + "atomic_load_explicit((device atomic_uint *)&" + a.buffer + "[" + base + " + " + std::to_string(first + k) + "], memory_order_relaxed)";
            const std::string type = "uint" + (a.count == 1 ? "" : n);
            body += "    " + type + " " + v + " = " + pick + type + "(" + list + ")" + (only.empty() ? "" : " : " + type + "(0u)") + ";\n";
            aggregates[value] = a;
            return;
        }
        if (a.count == 1) body += "    uint " + v + " = " + pick + a.buffer + "[" + at + "]" + (only.empty() ? "" : " : 0u") + ";\n";
        else
            body += "    uint" + n + " " + v + " = " + pick + "uint" + n + "(*(" + plain(r) + " packed_uint" + n + " *)&" + a.buffer + "[" + at + "])" +
                    (only.empty() ? "" : " : uint" + n + "(0u)") + ";\n";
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
            else body += "    *(" + plain(r) + " packed_uint" + n + " *)&" + where + " = packed_uint" + n + "(" + list + ");\n";
            k = end;
        }
    }
    // 纹理、类型缓冲上的原子：坐标（和层号）从第 first 个参数起
    bool texture_target(const Resource &r, const Inst &inst, size_t first, std::string &target)
    {
        if (r.shape == 10) {
            target = typed_at(r, word(inst.args[first]));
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
        const unsigned kind = (s.commutes - 1) % COMMUTES_WIDE;
        if (kind < 4 || !std::all_of(peeks.begin(), peeks.end(), [&](const auto &one) { return only_a_look(one.first, kind, false, [&](const Inst &inst) { return std::find(puts.begin(), puts.end(), std::make_pair(&inst, one.second)) != puts.end(); }); })) s.commutes = 0;
    }
    std::vector<const Inst *> makers;    // 每个值是哪条指令算出来的
    std::vector<const Inst *> wide_done; // 缓冲上做过的 64 位原子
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
    // kind 是哪种取大取小，puts 认要写的那一格。ordered：先后是定死的（一条线程自己两次写同一格），那 64 位的就不能放过高半截相等的：
    // 程序说「相等就不写」，看到旧的会再写一次，低半截大的赢，和照次序来的不一样
    bool only_a_look(unsigned peek, unsigned kind, bool ordered, const std::function<bool(const Inst &)> &puts) const
    {
        // AtomicBinOp：4 有符号取小、5 有符号取大、6 无符号取小、7 无符号取大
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
        const bool equal = ((how - 34) % 2 == 0) != (more == big); // 不过的那条路上，看到的数可能和它正好相等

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
                if (!write && puts(inst)) {
                    write = &inst;
                    continue;
                }
                if (inst.code == 34) { // 又一次写、写的是别处、组内屏障、看别的线程在不在的（谁进来了会变）
                    const Value *callee = inst.callee < m.values.size() ? &m.values[inst.callee] : nullptr;
                    const std::string fn = callee && callee->kind == Value::Function ? m.functions[callee->index].name : std::string();
                    if (fn.rfind("dx.op.", 0) != 0 || fn.find("atomic") != std::string::npos || fn.find("barrier") != std::string::npos || fn.find("ave") != std::string::npos || fn.find("uad") != std::string::npos ||
                        fn.find("tore") != std::string::npos || fn.find("ounter") != std::string::npos || fn.find("discard") != std::string::npos || fn.find("tream") != std::string::npos) return false; // 几何着色器出顶点、断条带的也算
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
            if (whole->bits != 64 || half->bits != 32 || part->extra[0] != 1 || (ordered && equal)) return false;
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

    // 多重采样的目标上，往可读写资源里写要自己管「算几回」（真 Windows 的回答，探针 mask_ 那几行）：一个像素只算一回；被 SampleMask 全盖掉的不算；
    // 丢弃以后的不算。里面有原子操作的，苹果的显卡一个采样点跑一回：只让头一个盖住的采样点写。kput、kgone 在函数开头（write）
    bool guarded() const { return s.stage == STAGE_PIXEL && options.many && !s.as_function; }
    void dx_op(const Inst &inst, const std::string &fn)
    {
        const uint64_t op = inst.args.empty() ? NONE : int_constant(inst.args[0]);
        const bool counts = op == 70 || op == 78 || op == 79; // 见 far_fence：写的先落地再数，数完了再读别人的
        if (counts) far_fence();
        guarded_op(inst, fn);
        if (counts) far_fence();
    }
    // 操作数都是 32 位整数。别的位宽没有程序用过，也没问过真 Windows：当场说没做，别翻出编不过的来
    bool words_only(const Inst &inst)
    {
        for (size_t i = 1; i < inst.args.size(); i++) {
            const Type *t = m.type(m.type_of(inst.args[i]));
            if (t && t->kind == TypeKind::Int && scalar_bits(m.type_of(inst.args[i])) == 32) continue;
            missing("不是 32 位整数的取位、插位、乘除");
            return false;
        }
        return true;
    }
    void guarded_op(const Inst &inst, const std::string &fn)
    {
        const uint64_t op = inst.args.empty() ? NONE : int_constant(inst.args[0]);
        const bool plain = op == 67 || op == 69 || op == 140, atomic = op == 70 || op == 78 || op == 79;
        const size_t before = body.size();
        one_op(inst, fn);
        if ((!plain && !atomic) || body.size() == before) return;
        const Resource *target = op == 70 ? nullptr : handle(inst.args[1]);
        std::string only = target ? inside(*target, inst.args[op == 78 ? 3 : 2]) : "";
        if (!guarded() && only.empty()) return;
        // 没轮到的：答 0；比较交换答比较值（算换成了），不然「没换成就再来」的循环永远转不出来（探针 mask_retry）。过界的答 0
        std::string rest = "0";
        if (guarded()) {
            if (op == 79) rest = only.empty() ? name(inst.args[5]) : only + " ? " + name(inst.args[5]) + " : 0";
            puts_guarded = true, atomics |= atomic;
            only = only.empty() ? turn : only + " && " + turn;
        }
        std::string text = body.substr(before), first;
        if (atomic) { // 答的值后面还要用：声明挪到外面
            const std::string head = "    " + type_name(inst.type) + " " + name(inst.value) + " = ";
            const size_t at = text.rfind(head);
            if (at == std::string::npos) return;
            first = head + rest + ";\n";
            text.replace(at, head.size(), "    " + name(inst.value) + " = ");
            static std::atomic<bool> told;
            if (guarded() && used(inst.value) && !told.exchange(true))
                fprintf(stderr, "keainie-d3d12: 没做 多重采样的目标上，像素着色器用原子操作答回来的数算颜色（一个像素里只有一个采样点拿得到，拿它再写缓冲的没事）\n");
        }
        body.replace(before, std::string::npos, first + "    if (" + only + ") {\n" + text + "    }\n");
    }
    const std::string turn = "kput && !kgone"; // 轮到这个采样点替整个像素写
    // 一个像素跑了好几回的（见 guarded），合计、挑头一条道这些只算轮到的那一回：D3D 一个像素是一条道（探针 mask_wave）
    // 凑 2x2 的道也不算（DXIL 说明里的 waveops-include-helper-lanes：不写就不算；探针 mask_wave_one）。答算数的条件，空的是都算
    std::string counted_lanes()
    {
        if (s.stage != STAGE_PIXEL) return "";
        if (!guarded() || !atomics_ahead || samples_ahead) return "!simd_is_helper_thread()";
        puts_guarded = atomics = true;
        return turn;
    }
    std::string first_lane(unsigned type, const std::string &value) // 头一条道的值
    {
        const std::string mine = counted_lanes();
        if (mine.empty()) return lanes_of(type, "simd_broadcast_first(", value, ")");
        turns = true;
        return lanes_of(type, "simd_shuffle(", value, ", keainie_first(" + mine + "))");
    }
    std::string sample_mask() const { return options.masked ? std::to_string(options.sample_mask) + "u" : "~0u"; }
    // centroid（D3D11.3 规格 3.5.5）：每个采样点都盖住了就是正中，不然是头一个盖住的，管线的 SampleMask 盖掉的也算没盖住（探针 mask_middle）；一个都没盖住的
    // （补齐 2x2 的）是掩码里头一个，掩码全开就是正中：旁边的像素拿它求导（探针 mask_middle_slope）。Metal 自己的 centroid 不知道有掩码，没盖住的也不在正中
    bool own_middle() const { return options.masked || options.many; }
    std::string middle(const std::string &from)
    {
        if (!own_middle()) return from + ".interpolate_at_centroid()";
        cover = true;
        const std::string seen = "keainie_seen(kcover, " + sample_mask() + ")";
        return "(" + seen + " == keainie_all() ? " + from + ".interpolate_at_center() : " + from + ".interpolate_at_sample(ctz(" + seen + ")))";
    }
    void one_op(const Inst &inst, const std::string &fn)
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
        // 波里合计的那几样：哪几条道算数（111、112 问自己是第几条、117 点名读一条，不看）
        const std::string mine = (op >= 110 && op <= 121 && op != 111 && op != 112 && op != 117) || op == 135 || op == 136 ? counted_lanes() : "";
        if (op == 78) { // AtomicBinOp，见 Shader::commutes
            const uint64_t kind = arg_int(2);
            const unsigned one = kind < 8 && !used(inst.value) ? (unsigned)kind + 1 + (type_name(inst.type) == "long" ? COMMUTES_WIDE : 0) : 0;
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
            if (e && s.stage == STAGE_PIXEL && e->system_value == 7) {
                missing("像素着色器读剔除距离");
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
                default: cover = true; from = "as_type<" + t + ">(kcover)"; break;
                }
                body += "    " + t + " " + v + " = " + from + ";\n";
                return;
            }
            if (!e || (row != NONE && row >= e->rows) || (column != NONE && column > 3)) {
                missing("LoadInput 的行号或列号超出这一项");
                return;
            }
            std::string col = column != NONE ? std::to_string(column) : word(inst.args[3]);
            if (s.stage == STAGE_HULL || s.stage == STAGE_DOMAIN) { // 第 4 个参数是第几个控制点。列号编译器出的总是常数，不是的就是坏的
                if (column == NONE || column >= e->columns) return missing("外壳、域着色器读的列号不对");
                pull(inst, "vin[" + control_point(inst.args[4], s.points_in) + "].", "i", *e, row, inst.args[2], col);
                return;
            }
            // 几何着色器的输入是一个图元的几个顶点：第 4 个参数是第几个顶点
            std::string where = s.stage == STAGE_GEOMETRY ? "vin[" + word(inst.args[4]) + "]." : pulled_inputs.count(e->id) ? "k" : "in.";
            std::string from = row_pick("i", *e, row, name(inst.args[2]), where.c_str()) + "[" + col + "]";
            if (s.stage == STAGE_GEOMETRY && e->system_value == 6) // 剪裁距离几行连着放在一个数组里（plain_fields）
                from = where + field("i", e->id) + "[" + (row != NONE ? std::to_string(row) + "u" : word(inst.args[2])) + " * " + std::to_string(e->columns) + "u + " +
                       (column != NONE ? std::to_string(column) + "u" : word(inst.args[3])) + "]";
            if (s.stage == STAGE_PIXEL && e->system_value == 3 && e->interpolation >= 5 && e->interpolation <= 7) { // 位置要采样点上的，不要像素正中的
                place = e->interpolation == 5 ? 2 : 1;
                (place == 1 ? sample_id : cover) = true;
                place_field = "in." + row_field("i", *e, 0);
                from = "kplace[" + col + "]";
            }
            // 像素着色器读的位置：第 4 个分量 D3D 是裁剪空间的 w，Metal 是它的倒数（探针 posw_*）
            if (s.stage == STAGE_PIXEL && e->system_value == 3 && column == 3) from = inst.exact ? exact(3, "float", "1.0f", from) : "1.0f / " + from;
            else if (s.stage == STAGE_PIXEL && e->system_value == 3 && column == NONE) from = "(" + col + " == 3u ? 1.0f / " + from + " : " + from + ")";
            body += "    " + type_name(inst.type) + " " + name(inst.value) + " = " + from + ";\n";
            return;
        }
        case 103:   // LoadOutputControlPoint(inputSigId, row, col, index)：给整块面算数的时候读算好的控制点
        case 104: { // LoadPatchConstant(inputSigId, row, col)：域着色器读；老字节码后面几段也读前面几段算的
            const bool point = op == 103;
            const Element *e = element(point ? s.outputs : s.constants, arg_int(1));
            const uint64_t row = arg_int(2), column = arg_int(3);
            if (!e || (row != NONE && row >= e->rows) || column == NONE || column >= e->columns) {
                missing("LoadOutputControlPoint、LoadPatchConstant 的行号或列号超出这一项");
                return;
            }
            const std::string from = point ? "vout[" + control_point(inst.args[4], s.points_out) + "]." : s.stage == STAGE_DOMAIN ? "constants." : "out.";
            pull(inst, from, point ? "o" : "c", *e, row, inst.args[2], std::to_string(column));
            return;
        }
        case 105: // DomainLocation(component)
            if (s.stage != STAGE_DOMAIN) missing("域着色器以外的 DomainLocation");
            body += "    float " + v + " = at[" + std::to_string(arg_int(1) & 3) + "];\n";
            return;
        case 107: // OutputControlPointID()
            if (s.stage != STAGE_HULL) missing("外壳着色器以外的 OutputControlPointID");
            body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(point);\n";
            return;
        case 106: // StorePatchConstant(outputSigID, row, col, value)
        case 5: { // StoreOutput(outputSigId, rowIndex, colIndex, value)
            if (s.stage == STAGE_HULL || op == 106) {
                const Element *e = element(op == 106 ? s.constants : s.outputs, arg_int(1));
                const uint64_t row = arg_int(2), column = arg_int(3);
                if (!e || (row != NONE && row >= e->rows) || column == NONE || column >= e->columns) {
                    missing("外壳着色器写的行号或列号超出这一项");
                    return;
                }
                const std::string col = "[" + std::to_string(column) + "] = " + name(inst.args[4]) + ";\n";
                for (unsigned k = row != NONE ? (unsigned)row : 0; k < (row != NONE ? (unsigned)row + 1 : e->rows); k++)
                    body += (row != NONE ? "    " : std::string(k ? "    else if (" : "    if (") + word(inst.args[2]) + " == " + std::to_string(k) + "u) ") + "out." +
                            row_field(op == 106 ? "c" : "o", *e, k) + col;
                return;
            }
            const Element *e = element(s.outputs, arg_int(1));
            uint64_t row = arg_int(2), column = arg_int(3);
            if (!e || (row != NONE && row >= e->rows) || (column != NONE && column > 3) || (scalar_output(*e) && (row != 0 || column != 0))) {
                missing("StoreOutput 的行号或列号超出这一项");
                return;
            }
            if (ignored_output(*e)) return;
            std::string value = name(inst.args[4]);
            if (e->system_value == 6) { // 剪裁距离：几组都放在一个数组里
                body += "    out.kclip[" + std::to_string(clip_place(s, *e)) + "u + " + (row != NONE ? std::to_string(row * e->columns) + "u" : word(inst.args[2]) + " * " + std::to_string(e->columns) + "u") + " + " +
                        (column != NONE ? std::to_string(column) + "u" : word(inst.args[3])) + "] = " + value + ";\n";
                if (s.as_function) return; // 拼网格着色器的，出顶点时再抄（write_function）
            }
            if (e->system_value == 4 || e->system_value == 5 || e->system_value == 10 || e->system_value == 14) value = "as_type<uint>(" + value + ")";
            if (picks_place(*e)) { // 不经几何着色器，自己说画到第几层、第几个视口
                body += std::string("    out.") + (e->system_value == 4 ? "klayer" : "kview") + " = " + value + ";\n";
                value = value + " < " + (e->system_value == 4 ? "klayers" : std::to_string(MAX_VIEWPORTS) + "u") + " ? " + value + " : 0u";
            }
            if (scalar_output(*e)) {
                body += "    out." + field("o", e->id) + " = " + value + ";\n";
                return;
            }
            std::string col = "[" + (column != NONE ? std::to_string(column) : word(inst.args[3])) + "]";
            if (row != NONE) {
                body += "    out." + row_field("o", *e, row) + col + " = " + as_target(*e, (unsigned)row, value) + ";\n";
                return;
            }
            for (unsigned k = 0; k < e->rows; k++)
                body += std::string(k ? "    else if" : "    if") + " (" + word(inst.args[2]) + " == " + std::to_string(k) + "u) out." +
                        row_field("o", *e, k) + col + " = " + as_target(*e, k, value) + ";\n";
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
        case 100: // GSInstanceID()：[instance(n)] 里这是第几遍；老字节码的外壳着色器：这一段的第几遍
            if (s.stage != STAGE_GEOMETRY && s.stage != STAGE_HULL) missing("几何着色器以外的 GSInstanceID");
            body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(gsi);\n";
            return;
        case 108: // PrimitiveID()：几何着色器读这一回的输入图元是第几个
            if (s.stage != STAGE_GEOMETRY && s.stage != STAGE_HULL && s.stage != STAGE_DOMAIN) missing("几何、外壳、域着色器以外的 PrimitiveID");
            body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(primitive);\n";
            return;
        case 57: { // CreateHandle(resourceClass, rangeId, index, nonUniformIndex)
            uint64_t cls = arg_int(1), id = arg_int(2);
            for (size_t i = 0; i < s.resources.size(); i++) {
                if (s.resources[i].part || s.resources[i].counter || s.resources[i].cls != cls || s.resources[i].id != id) continue;
                element_of(inst, i, inst.args[3]);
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
            std::string extra = (layer.empty() ? "" : ", " + layer) + (op == 62 ? ", level(" + bias_of(*smp) + " + " + name(inst.args[10]) + ")" : biased(*smp, op == 61 ? name(inst.args[10]) : ""));
            if (r->shape != 5 && r->shape != 9) extra += offsets(inst, 7, dims);
            std::string elem = component(r->element);
            body += "    " + elem + "4 " + v + " = " + texel4(*r, resource_name(*r) + ".sample(" + resource_name(*smp) + ", " + coord + extra + ")") + ";\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 64:   // SampleCmp(srv, sampler, coord0..3, offset0..2, compareValue, clamp)：自己挑细节层
        case 65:   // SampleCmpLevelZero(srv, sampler, coord0..3, offset0..2, compareValue)：拿纹素和比较值比，答 0 或 1，线性过滤时按权重混
        case 74: { // TextureGatherCmp(srv, sampler, coord0..3, offset0, offset1, channel, compareValue)：那四个纹素各比各的
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            if (r->shape != 2 && r->shape != 7 && r->shape != 5 && r->shape != 9) {
                missing("这种纹理的比较采样（形状 " + std::to_string(r->shape) + "）");
                return;
            }
            if (!r->depth) { // 先记下，整个着色器按深度纹理重翻一遍（见 translate）
                want_depth.insert((unsigned)(r - s.resources.data()));
                const std::string elem = fn.find(".f16") != std::string::npos ? "half" : "float";
                body += "    " + elem + "4 " + v + " = " + elem + "4(0);\n";
                aggregates[inst.value] = { v, elem, "", "", {} };
                return;
            }
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            if (op == 64 && s.stage != STAGE_PIXEL) missing("像素着色器以外的 SampleCmp");
            if (op == 64 && !is_undef(inst.args[11])) missing("SampleCmp 带最小细节层夹值");
            if (op == 74 && arg_int(9) != 0) missing("深度纹理 GatherCmp 红以外的通道");
            std::string extra = (layer.empty() ? "" : ", " + layer) + ", " + against(*r, name(inst.args[10])) + (op == 65 ? ", level(" + bias_of(*smp) + ")" : op == 64 ? biased(*smp, "") : ""); // 「只看第 0 级」的也加偏移（探针 usual_compare_biased）
            if (r->shape != 5 && r->shape != 9) extra += offsets(inst, 7, 2);
            const std::string elem = fn.find(".f16") != std::string::npos ? "half" : "float";
            body += "    " + elem + "4 " + v + " = " + elem + "4(" + resource_name(*r) + (op == 74 ? ".gather_compare(" : ".sample_compare(") + resource_name(*smp) + ", " + coord + extra + "));\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 81: { // CalculateLOD(srv, sampler, coord0..2, clamped)：采样会落在哪一级，第 6 个参数是夹不夹在采样器给的范围里
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            const Constant *which = m.constant(inst.args[6]); // 一位的「真」存成 -1
            const bool clamped = which && which->kind == Constant::Int && which->bits;
            if (s.stage != STAGE_PIXEL || !which) {
                missing("CalculateLevelOfDetail 的这种用法");
                return;
            }
            if (!options.level_queries) return missing("CalculateLevelOfDetail（这块显卡问不了落在哪一级）");
            std::string coord, layer; // 数组的层号不算在里面（文档「CalculateLevelOfDetail」）
            Inst whole = inst;
            whole.args.insert(whole.args.begin() + 6, inst.args[5]); // coordinates 要四个坐标：第四个是立方体数组的层号，用不着
            if (!coordinates(*r, whole, 3, false, coord, layer)) return;
            // 先加采样器的偏移、再夹到采样器的范围和有的级里，下限说了算（D3D11.3 规格 7.18.11；探针 usual_level_clamped、usual_cube_clamped）
            std::string lod = resource_name(*r) + ".calculate_unclamped_lod(" + resource_name(*smp) + ", " + coord + ") + " + bias_of(*smp);
            if (clamped) {
                const std::string least = smp->heap.empty() ? "as_type<float>(" + fact(*smp, FACT_LOD_MIN) + ")" : "as_type<float2>(" + smp->heap + ".offset).x",
                                  most = smp->heap.empty() ? "as_type<float>(" + fact(*smp, FACT_LOD_MAX) + ")" : "as_type<float2>(" + smp->heap + ".offset).y";
                lod = "max(max(" + least + ", 0.0f), min(min(" + most + ", float(" + resource_name(*r) + ".get_num_mip_levels() - 1u)), " + lod + "))";
            }
            body += "    float " + v + " = " + lod + ";\n";
            return;
        }
        case 87:   // EvalSnapped(inputSigId, rowIndex, colIndex, offsetX, offsetY)：离像素正中横竖各几个十六分之一，只看低 4 位（文档「EvaluateAttributeSnapped」）
        case 88:   // EvalSampleIndex(inputSigId, rowIndex, colIndex, sampleIndex)
        case 89: { // EvalCentroid(inputSigId, rowIndex, colIndex)
            const Element *e = element(s.inputs, arg_int(1));
            const uint64_t row = arg_int(2), column = arg_int(3);
            if (!e || s.stage != STAGE_PIXEL || row == NONE || row >= e->rows || column > 3 || e->system_value) {
                missing("EvaluateAttribute 的行号、列号不是常量，或者是系统值");
                return;
            }
            const std::string from = "in." + row_field("i", *e, row), col = "[" + std::to_string(column) + "]";
            std::string at;
            if (!pulled_inputs.count(e->id)) at = from; // 不插值的（nointerpolation）：在哪儿都一样
            else if (op == 88) at = from + ".interpolate_at_sample(" + word(inst.args[4]) + ")";
            else if (op == 89) at = middle(from);
            else at = from + ".interpolate_at_offset(float2(int2(" + word(inst.args[4]) + ", " + word(inst.args[5]) + ") << 28 >> 28) / 16.0f + 0.5f)";
            body += "    " + type_name(inst.type) + " " + v + " = " + at + col + ";\n";
            return;
        }
        case 75: { // Texture2DMSGetSamplePosition(srv, index)：相对像素正中。按标准的摆法（D3D11.3 规格「Standard sample patterns」），十六分之一为一格
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (r->shape != 3 && r->shape != 8) {
                missing("GetSamplePosition 的不是多重采样纹理");
                return;
            }
            sample_places = true;
            body += "    float2 " + v + " = keainie_sample_place(" + resource_name(*r) + ".get_num_samples(), " + word(inst.args[2]) + ");\n";
            aggregates[inst.value] = { v, "float", "", "", {} };
            return;
        }
        case 76: // RenderTargetGetSamplePosition(index)：过了界的答 0（探针 usual_places_over）
            body += "    uint " + v + "i = " + word(inst.args[1]) + ";\n    float2 " + v + " = " + v + "i < get_num_samples() ? get_sample_position(" + v + "i) - 0.5f : float2(0.0f);\n";
            aggregates[inst.value] = { v, "float", "", "", {} };
            return;
        case 77: // RenderTargetGetSampleCount()
            body += "    int " + v + " = int(get_num_samples());\n";
            return;
        case 41: case 42: case 43: { // IMul、UMul(a, b)：答 {高 32 位, 低 32 位}；UDiv(a, b)：答 {商, 余数}，除以 0 两个都是全 1（DXIL.rst、探针 others_bits_*）。微软的编译器不生成，别家的会
            if (!words_only(inst)) return;
            const std::string a = word(inst.args[1]), b = word(inst.args[2]), low = v + "l";
            if (op == 43) body += "    int " + v + " = " + b + " == 0u ? -1 : as_type<int>(" + a + " / " + b + ");\n    int " + low + " = " + b + " == 0u ? -1 : as_type<int>(" + a + " % " + b + ");\n";
            else body += "    int " + v + " = " + (op == 41 ? "mulhi(as_type<int>(" + a + "), as_type<int>(" + b + "))" : "as_type<int>(mulhi(" + a + ", " + b + "))") + ";\n    int " + low +
                         " = as_type<int>(" + a + " * " + b + ");\n";
            aggregates[inst.value] = { "", "", "", "", { v, low } };
            return;
        }
        case 44: case 45: { // UAddc(a, b)、USubb(a, b)：答 {和、差，进位、借位}
            const std::string t = type_name(m.type_of(inst.args[1])), u = t == "long" ? "ulong" : "uint", a = "as_type<" + u + ">(" + name(inst.args[1]) + ")",
                              b = "as_type<" + u + ">(" + name(inst.args[2]) + ")", carry = v + "c";
            body += "    " + t + " " + v + " = as_type<" + t + ">(" + a + (op == 44 ? " + " : " - ") + b + ");\n    bool " + carry + " = " +
                    (op == 44 ? "as_type<" + u + ">(" + v + ") < " + a : a + " < " + b) + ";\n";
            aggregates[inst.value] = { "", "", "", "", { v, carry } };
            return;
        }
        case 50: // Msad(ref, src, accum)：四个字节各算差的绝对值加起来，参考的那个字节是 0 的不算（DXIL.rst「Msad」）
            sad = true;
            body += "    int " + v + " = as_type<int>(keainie_msad(" + word(inst.args[1]) + ", " + word(inst.args[2]) + ", " + word(inst.args[3]) + "));\n";
            return;
        case 70: { // BufferUpdateCounter(uav, 1 或 -1)：加的答加之前的，减的答减之后的（探针 usual_count）
            const uint64_t step = arg_int(2) & 0xff;
            const auto in_heap = heap_handles.find(inst.args[1]);
            const auto direct = handles.find(inst.args[1]);
            if (in_heap == heap_handles.end() && direct == handles.end()) {
                handle(inst.args[1]);
                return;
            }
            if (step != 1 && step != 0xff) {
                missing("计数器加减的不是 1");
                return;
            }
            std::string at, ok; // 视图没给计数器的（空视图）：答 0，什么也不动（探针 usual_count_null）
            if (in_heap != heap_handles.end()) { // 那一格的 offset 放的是计数器的地址，没给计数器的格子里放的是别的
                const std::string cell = heap_resources[in_heap->second].heap;
                at = "((device atomic_uint *)" + cell + ".offset)", ok = "(" + cell + ".meta & 255u) == " + std::to_string(COUNTED_BUFFER) + "u";
            } else {
                const size_t counter = counter_of(direct->second);
                at = resource_name(s.resources[counter]), ok = fact(counter, FACT_BYTES) + " != 0u";
            }
            std::string call = "atomic_fetch_" + std::string(step == 1 ? "add" : "sub") + "_explicit(" + at + ", 1u, memory_order_relaxed)";
            if (s.stage == STAGE_COMPUTE || s.stage == STAGE_PIXEL) lane_index = true, call = "simd_shuffle(" + call + ", ushort(lane))"; // 见 AtomicBinOp
            if (step != 1) call += " - 1u";
            body += "    int " + v + " = as_type<int>(" + ok + " ? " + call + " : 0u);\n";
            return;
        }
        case 63: { // SampleGrad(srv, sampler, coord0..3, offset0..2, ddx0..2, ddy0..2, clamp)
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            if (!is_undef(inst.args[16])) missing("SampleGrad 带最小细节层夹值");
            unsigned dims = r->shape == 1 || r->shape == 6 ? 1 : r->shape == 4 || r->shape == 5 || r->shape == 9 ? 3 : 2;
            const std::string grow = "g" + std::to_string(inst.value); // 导数放大 2 的几次方，落的那一级就正好挪这么多
            body += "    float " + grow + " = exp2(" + bias_of(*smp) + ");\n";
            auto vec = [&](size_t first) {
                std::string list;
                for (unsigned k = 0; k < dims; k++) list += (k ? ", " : "") + name(inst.args[first + k]);
                return "float" + std::to_string(std::max(dims, 2u)) + "(" + list + (dims == 1 ? ", 0.0f)" : ")") + " * " + grow;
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
            std::string elem = component(r->element), got = resource_name(*r) + ".gather(" + resource_name(*smp) + ", " + coord + extra + ")";
            if (r->depth && elem != "float") got = elem + "4(" + got + ")"; // 见 texel4
            body += "    " + elem + "4 " + v + " = " + got + ";\n";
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
            case 10: x = typed_count(*r); break;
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
            const bool over = levels && r->shape != 10 && !mip.empty() && int_constant(inst.args[2]) != 0; // 过了界的那一级：四个都答 0（探针 last_sizes；规格说级数照答，真 Windows 不是）
            body += "    uint4 " + v + " = " + (over ? mip + " >= " + n + ".get_num_mip_levels() ? uint4(0u) : " : "") + "uint4(" + x + ", " + y + ", " + z + ", " + w + ");\n";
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
            std::string elem = component(r->element);
            std::string read = texel4(*r, resource_name(*r) + ".read(" + coord + (layer.empty() ? "" : ", " + layer) + mip + ")");
            read = through_wide(*r, "READ", read);
            land(*r, inst);
            body += "    " + elem + "4 " + v + " = " + read + ";\n";
            aggregates[inst.value] = { v, elem, "", "", {} };
            return;
        }
        case 68:   // BufferLoad(srv, index, wot)
        case 69: { // BufferStore(uav, coord0, coord1, value0..3, mask)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (r->shape == 10) { // 类型缓冲：照描述符的格式转成四个分量
                std::string elem = component(r->element),
                            index = typed_at(*r, word(inst.args[2]));
                if (op == 68) {
                    land(*r, inst);
                    const std::string read = resource_name(*r) + ".read(" + index + ")";
                    body += "    " + elem + "4 " + v + " = " + through_wide(*r, "READ", read) + ";\n";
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
                land(*r, inst);
                const std::string value = elem + "4(" + parts + ")";
                body += "    " + resource_name(*r) + ".write(" + through_wide(*r, "WRITE", value) + ", " + index + ");\n";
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
                buffer_load(inst.value, *r, base, 1, inside(*r, inst.args[2]));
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
            for (size_t i = 0; i < s.resources.size(); i++) {
                const Resource &r = s.resources[i];
                if (r.part || r.counter || r.cls != field[3] || r.space != field[2] || r.lower != field[0]) continue;
                element_of(inst, i, inst.args[2]);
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
                // 资源的样子（真 Windows 的 dxc 编出来的对照着读）：第一个数低 8 位是形状、第 12 位是可读写、第 14 位是全局一致、第 15 位是比较采样器；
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
                r.shared = r.cls == CLASS_UAV && (w0 & 0x4000);
                if (r.shape == 12) r.stride = (unsigned)w1;
                else if (r.shape == 13) r.stride = (unsigned)w1;
                else if (r.shape != 11 && r.shape != 14) r.element = (unsigned)(w1 & 0xff);
                r.id = 1000 + (unsigned)heap_resources.size();
                if (from_heap->second.second != (r.cls == CLASS_SAMPLER)) {
                    missing("从采样器堆里取的不是采样器（或者反过来）");
                    return;
                }
                from_cell(inst.value, r, from_heap->second.first);
                return;
            }
            auto picked = heap_handles.find(inst.args[1]); // 资源数组里挑的：比较采样看的是标过样子的这个句柄
            if (picked != heap_handles.end()) {
                Resource r = heap_resources[picked->second];
                std::string cell = r.heap.substr(r.heap.find('[') + 1);
                cell.pop_back();
                from_cell(inst.value, r, cell);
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
            if (op == 22 && s.keeps_nan && t == "float") { // 无穷的小数部分是 NaN（old_float_05）；Metal 的 fract 答 0
                define_real(inst, t, "((as_type<uint>(" + a + ") & 0x7fffffffu) == 0x7f800000u ? NAN : fract(" + a + "))");
                return;
            }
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
        case 51: case 52: { // Ibfe、Ubfe(宽, 从哪一位起, 值)：宽、起点只看低 5 位；宽是 0 答 0，到头了的只右移（DXIL.rst）。微软的编译器不生成，Mesa 的到处用
            if (!words_only(inst)) return;
            const std::string type = type_name(inst.type), wide = "(" + word(inst.args[1]) + " & 31u)", from = "(" + word(inst.args[2]) + " & 31u)", x = word(inst.args[3]);
            if (op == 52) body += "    " + type + " " + v + " = " + type + "((" + x + " >> " + from + ") & ((1u << " + wide + ") - 1u));\n";
            else body += "    " + type + " " + v + " = " + type + "(" + wide + " == 0u ? 0 : " + wide + " + " + from + " < 32u ? as_type<int>(" + x + " << (32u - " + wide + " - " + from + ")) >> (32u - " + wide + ") : as_type<int>(" + x + ") >> " + from + ");\n";
            return;
        }
        case 53: { // Bfi(宽, 从哪一位起, 塞进去的, 底子)
            if (!words_only(inst)) return;
            const std::string type = type_name(inst.type), from = "(" + word(inst.args[2]) + " & 31u)", mask = "(((1u << (" + word(inst.args[1]) + " & 31u)) - 1u) << " + from + ")";
            body += "    " + type + " " + v + " = " + type + "(((" + word(inst.args[3]) + " << " + from + ") & " + mask + ") | (" + word(inst.args[4]) + " & ~" + mask + "));\n";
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
            far_fence(); // 上面那句只管同一组的。程序只写了等自己那组的也要：单遍生成 mip 的就这么写（探针 last_own_turns_far）
            return;
        }
        case 130: // LegacyF32ToF16(value)：低 16 位是半精度
            // 向 0 舍，放不下的大数是 65504（探针 math_half_*）；Metal 的转换舍到最近、放不下是无穷，绝对值变大了就退一格
            half_bits = true;
            body += "    int " + v + " = keainie_half_bits(" + name(inst.args[1]) + ");\n";
            return;
        case 131: { // LegacyF16ToF32(value)：取低 16 位当半精度。无穷和 NaN 照位拼（硬件转换会把发信号的 NaN 改成安静的，真 Windows 保留原样）
            // 看不到 NaN 的位的（接着就拿去算、去比）直接让硬件换，小程序里量过快一倍多
            const Inst *shift = made(inst.args[1]);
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
                buffer_load(inst.value, *r, base, words, inside(*r, inst.args[2]));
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
                        body += "    *(" + plain(*r) + " packed_uint2 *)&" + resource_name(*r) + "[" + at + " + " + std::to_string(2 * k) + "] = packed_uint2(as_type<uint2>(" + name(inst.args[4 + k]) + "));\n";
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
            value = through_wide(*r, "WRITE", value);
            land(*r, inst);
            body += "    " + resource_name(*r) + ".write(" + value + ", " + coord + (layer.empty() ? "" : ", " + layer) + ");\n";
            return;
        }
        case 82: // Discard(condition)。丢了以后的写不算数（探针 mask_gone）；一个采样点跑一回时 Metal 拦不住，自己记着
            body += "    if (" + name(inst.args[1]) + ") " + (guarded() ? "{ kgone = true; discard_fragment(); }\n" : "discard_fragment();\n");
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
            body += "    bool " + v + " = " + (mine.empty() ? std::string("simd_is_first()") : "simd_prefix_exclusive_sum(uint(" + mine + ")) == 0u && " + mine) + ";\n";
            return;
        case 111: case 112: // WaveGetLaneIndex、WaveGetLaneCount
            if (op == 111) lane_index = true;
            else lane_count = true;
            body += "    int " + v + " = as_type<int>(" + (op == 111 ? "lane" : "lanes") + ");\n";
            return;
        case 113: case 114: // WaveAnyTrue、WaveAllTrue
            body += "    bool " + v + " = " + (op == 113 ? "simd_any(" : "simd_all(") + name(inst.args[1]) + (mine.empty() ? "" : op == 113 ? " && " + mine : " || !(" + mine + ")") + ");\n";
            return;
        case 115: // WaveActiveAllEqual
            body += "    bool " + v + " = simd_all(" + name(inst.args[1]) + " == " + first_lane(m.type_of(inst.args[1]), name(inst.args[1])) + (mine.empty() ? "" : " || !(" + mine + ")") + ");\n";
            return;
        case 116: { // WaveActiveBallot(condition)：四个 32 位，SIMD 组是 32 个线程，后三个是 0
            body += "    uint4 " + v + " = uint4(uint(ulong(simd_ballot(" + name(inst.args[1]) + (mine.empty() ? "" : " && " + mine) + "))), 0u, 0u, 0u);\n";
            aggregates[inst.value] = { v, "uint", "", "", {} };
            return;
        }
        case 117: // WaveReadLaneAt(value, lane)
            body += "    " + type_name(inst.type) + " " + v + " = " + lanes_of(inst.type, "simd_shuffle(", name(inst.args[1]), ", ushort(" + word(inst.args[2]) + "))") + ";\n";
            return;
        case 118: // WaveReadLaneFirst(value)
            body += "    " + type_name(inst.type) + " " + v + " = " + first_lane(inst.type, name(inst.args[1])) + ";\n";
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
            if (!mine.empty()) { // 不算数的给不碍事的那个数
                const std::string limits = "numeric_limits<" + std::string(unsigned_ ? "u" : "") + t + ">::", least = t == "float" || t == "half" ? "-" + limits + "infinity()" : limits + "min()",
                                  most = t == "float" || t == "half" ? limits + "infinity()" : limits + "max()", none = kind == 0 ? "0" : kind == 1 ? "1" : kind == 2 ? most : least;
                x = "(" + mine + " ? " + x + " : " + t + "(" + none + "))";
            }
            if (t == "long") { // Metal 的波操作不收 64 位的：拆成几个 32 位的算（探针 last_wide_waves）。HLSL 里 WaveActiveSum(1) 的 1 就是 64 位的
                wide_waves = true;
                fn = op == 121 ? (kind == 0 ? "keainie_wave_before(" : "keainie_wave_product(true, ") : kind == 0 ? "keainie_wave_sum(" : kind == 1 ? "keainie_wave_product(false, " : kind == 2 ? "keainie_wave_min(" : "keainie_wave_max(";
                body += "    long " + v + " = " + fn + x + (op == 119 && kind > 1 ? unsigned_ ? ", 0u" : ", 0x80000000u" : "") + ");\n";
                return;
            }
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
            const std::string t = type_name(inst.type), x = name(inst.args[1]), given = !mine.empty() ? "(" + mine + " ? " + x + " : " + t + "(" + (kind ? "0" : "-1") + "))" : x;
            body += "    " + t + " " + v + " = " + (t == "long" ? "as_type<long>(" + std::string(bits[kind]) + "(as_type<uint2>(" + given + ")))" : bits[kind] + ("(" + given + ")")) + ";\n";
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
                s.msl_version = std::max(s.msl_version, 31u);
                std::string target, elem = component(r->element);
                if (!texture_target(*r, inst, 3, target)) return;
                land(*r, inst);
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
                    if (r->heap.empty()) wide.insert(std::make_pair((unsigned)r->cls, r->id));
                    const std::string n = resource_name(*r), mine = " as_type<ulong>(" + name(inst.args[6]) + ")", there = kind == 7 ? " >=" : " <=";
                    const std::string turn = "    " + n + (kind == 7 ? ".atomic_max(" : ".atomic_min(") + target + "," + mine + ");\n";
                    // 见 find_stale。别的线程写得更大（更小）也算看到了；有人拿平常的写盖掉了、凑 2x2 的像素（它们的原子不算数）就看不到，所以有数。
                    // 写到外面去的不看：那是合法的，什么也不写，读出来是 0，会白转满
                    std::string coord, layer, inside = r->shape == 10 ? target + " < " + n + ".get_width()" : "";
                    if (r->shape != 10) {
                        if (!coordinates(*r, inst, 3, true, coord, layer)) return;
                        inside = "all(" + coord + (r->shape == 4 ? " < uint3(" : " < uint2(") + n + ".get_width(), " + n + ".get_height()" + (r->shape == 4 ? ", " + n + ".get_depth()" : "") + "))" +
                                 (layer.empty() ? "" : " && uint(" + layer + ") < " + n + ".get_array_size()");
                    }
                    if (s.stage == STAGE_PIXEL) inside += " && !simd_is_helper_thread()";
                    const std::string fence = "    " + n + ".fence();\n", seen = n + ".read(" + target + ").x" + there + mine;
                    const std::string watch = "    if (" + inside + ") for (uint n = 0u; n < 64u; n++) {\n        " + n + ".fence();\n        if (" + seen + ") break;\n    }\n";
                    if (wary.count(&inst)) body += (stale.count(&inst) ? "" : fence) + "    if (!(" + seen + ")) {\n" + turn + watch + "    }\n"; // stale 的上面隔过了
                    else body += turn + (settles.count(&inst) ? watch : "");
                    body += "    long " + v + " = 0;\n";
                    return;
                }
                std::string call = resource_name(*r) + "." + tfns[kind] + "(" + target + ", " + elem + "4(as_type<" + elem + ">(" + name(inst.args[6]) + "))).x";
                if (s.stage == STAGE_COMPUTE || s.stage == STAGE_PIXEL) {
                    lane_index = true;
                    call = "simd_shuffle(" + call + ", ushort(lane))";
                }
                body += "    " + t + " " + v + " = as_type<" + t + ">(" + call + ");\n";
                if (asked.count(&inst)) body += "    if (as_type<uint>(" + v + ") == 0xfffffff0u) " + resource_name(*r) + ".fence();\n"; // 见 find_stale。比的是哪个数都行，比中了也只是多隔一道
                return;
            }
            std::string base = r->shape == 12
                                   ? "((" + word(inst.args[3]) + " * " + std::to_string(r->stride) + "u + " + word(inst.args[4]) + ") >> 2)"
                                   : "(" + word(inst.args[3]) + " >> 2)";
            static const char *const fns[] = { "add", "and", "or", "xor", "min", "max", "min", "max", "exchange" };
            if (type_name(inst.type) == "long") { // 64 位：不要原值的，与、或、异或、加能拆成两半各做各的，做完的结果一样；取大、取小 Metal 有整个的（苹果 8 代起，只有无符号的）
                if (used(inst.value) || kind == 4 || kind == 5 || kind == 8) {
                    missing("缓冲上的 64 位原子：要原值的、有符号的取大取小、换");
                    return;
                }
                if (kind >= 6 && !options.wide_texture_atomics) {
                    missing("缓冲上的 64 位取大取小（这块显卡没有，要 M2 起）");
                    return;
                }
                // 拆成两半的不是一个整的：别的线程同时在同一格上做另一种，能插进两半中间，做出哪种先后都得不出来的数。都是同一种的，怎么插结果都一样。
                // 是不是同一格、会不会同时，翻的时候多半看不出来（两个字段、两段、隔着屏障、走不同的分支都常见，都没事），所以照翻，日志里说一声
                for (const Inst *other : wide_done) {
                    const unsigned was = (unsigned)int_constant(other->args[2]);
                    if (was == kind || (was >= 6 && kind >= 6) || differ(other->args[3], inst.args[3]) || differ(other->args[4], inst.args[4])) continue;
                    Own one, two;
                    own_texture(other->args[1], one), own_texture(inst.args[1], two);
                    if (!same_resource(one, two)) continue;
                    s.notes.push_back("一个缓冲上混着两种 64 位原子（" + std::to_string(was) + "、" + std::to_string(kind) + "），要是有线程同时在同一格上各做一种，结果可能不对");
                    break;
                }
                wide_done.push_back(&inst);
                const std::string words = "&" + resource_name(*r) + "[" + base + "]", x = "e" + std::to_string(inst.value);
                if (kind >= 6)
                    body += std::string("    atomic_") + fns[kind] + "_explicit((device atomic_ulong *)" + words + ", as_type<ulong>(" + name(inst.args[6]) + "), memory_order_relaxed);\n";
                else {
                    const std::string half = std::string("atomic_fetch_") + fns[kind] + "_explicit((device atomic_uint *)" + words, order = ", memory_order_relaxed)";
                    std::string low = half + ", " + x + ".x" + order, high = x + ".y";
                    body += "    const uint2 " + x + " = as_type<uint2>(" + name(inst.args[6]) + ");\n";
                    if (kind == 0) { // 低半截满了往高半截进一：看的是自己加的时候的原值，照下面的办法洗一次
                        if (s.stage == STAGE_COMPUTE || s.stage == STAGE_PIXEL) lane_index = true, low = "simd_shuffle(" + low + ", ushort(lane))";
                        body += "    const uint " + x + "_low = " + low + ";\n";
                        high += " + uint(" + x + "_low + " + x + ".x < " + x + ".x)";
                    } else body += "    " + low + ";\n";
                    body += "    " + half + " + 1, " + high + order + ";\n";
                }
                body += "    long " + v + " = 0;\n";
                return;
            }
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
                s.msl_version = std::max(s.msl_version, 31u);
                std::string target, elem = component(r->element);
                if (!texture_target(*r, inst, 2, target)) return;
                land(*r, inst);
                if (elem != "int" && elem != "uint") {
                    missing("浮点纹理上的比较交换");
                    return;
                }
                body += "    " + elem + "4 " + ev + "_4 = " + elem + "4(as_type<" + elem + ">(" + cmp + "));\n    for (uint n = 0u; n < 4096u && !" + resource_name(*r) + ".atomic_compare_exchange_weak(" +
                        target + ", &" + ev + "_4, " + elem + "4(as_type<" + elem + ">(" + desired + "))) && as_type<uint>(" + ev + "_4.x) == " + cmp + "; n++) {}\n";
                body += "    uint " + ev + " = as_type<uint>(" + ev + "_4.x);\n";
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
            cover = cover_asked = true;
            body += "    int " + v + " = as_type<int>(kcover);\n";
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
            body += "    int " + v + " = int(popcount(ulong(simd_ballot(" + name(inst.args[1]) + (mine.empty() ? "" : " && " + mine) + "))));\n";
            return;
        case 136: // WavePrefixBitCount(condition)：前面的道里几条是真
            body += "    int " + v + " = int(simd_prefix_exclusive_sum(uint(" + name(inst.args[1]) + (mine.empty() ? "" : " && " + mine) + ")));\n";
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
            from = a.constant ? "uint2(*(constant packed_uint2 *)&" + a.buffer + "[" + a.base + " + " + std::to_string(2 * k) + "])" : a.var + "_" + std::to_string(k);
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
    size_t table_items = 0;
    std::string constant_text(unsigned value, unsigned type)
    {
        const Constant *c = m.constant(value);
        const Type *t = m.type(type);
        if (!c || !t || ++table_items > 1u << 22) {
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
        for (auto at = recast_from.find(source); at != recast_from.end(); at = recast_from.find(at->second))
            if (at->second == value) return missing("指针换类型换回了自己");
        if (source == value) return missing("指针换类型换回了自己");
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
    unsigned pointing = 0;
    std::string pointer(unsigned value)
    {
        auto at = pointers.find(value);
        if (at != pointers.end()) return at->second;
        struct Deeper {
            unsigned &n;
            explicit Deeper(unsigned &count) : n(count) { n++; }
            ~Deeper() { n--; }
        } deeper(pointing);
        if (pointing > 64) {
            missing("指针套得太深");
            return "g_bad";
        }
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
                const auto table = tables.find(args[0]); // 程序级的常量表：过界的读什么都行，可不能读到表外面几 GB 的地方去
                const bool fixed = table != tables.end() && table->second.fixed;
                body += "    uint " + index + " = " + (fixed ? "min(" : "") + word(args[k]) + (fixed ? ", " + std::to_string(table->second.count - 1) + "u)" : std::string()) + ";\n";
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
    // 抄来的数组的一格：常量缓冲里它原来的地方。过了数组的界按最后一格算（文档没说答什么，只是不许读到没抄过的地方去）
    std::string copied(const Copy &from, const Inst &inst)
    {
        const Resource *r = handle(from.handle); // 在函数开头那一块里取的（find_copies），到这里一定已经有了
        if (!r) return "0";
        const std::string cells = "as_type<" + type_name(m.type(stored_type(inst.args[0]))->elems[0]) + ">(" + resource_name(*r) + "[";
        const uint64_t at = int_constant(inst.args[2]);
        if (at != NONE) {
            const uint64_t i = std::min(at, from.count - 1), cell = from.column + i % from.stride;
            return cells + std::to_string(from.row + i / from.stride * from.step + cell / 4) + "u][" + std::to_string(cell % 4) + "])";
        }
        const std::string i = "i" + std::to_string(inst.value) + "_2", row = std::to_string(from.row) + "u + ";
        body += "    uint " + i + " = min(" + word(inst.args[2]) + ", " + std::to_string(from.count - 1) + "u);\n";
        if (from.stride == 1) return cells + row + i + (from.step == 1 ? "" : " * " + std::to_string(from.step) + "u") + "][" + std::to_string(from.column) + "])";
        if (from.stride == 4 * from.step) return cells + row + "(" + i + " >> 2)][" + i + " & 3u])"; // 一行挨一行，中间没空的
        const std::string wide = std::to_string(from.stride) + "u";
        return cells + row + i + " / " + wide + " * " + std::to_string(from.step) + "u][" + std::to_string(from.column) + "u + " + i + " % " + wide + "])";
    }
    // 整数算式拆成 base × scale + add（照 32 位绕回）；base 是 NONE 的就是常数
    struct Line { unsigned base = NONE; uint32_t scale = 0, add = 0; };
    Line line(unsigned value, const std::vector<const Inst *> &from, int deep = 0) const
    {
        const uint64_t c = int_constant(value);
        if (c != NONE) return { NONE, 0, (uint32_t)c };
        const Line whole = { value, 1, 0 };
        const Inst *inst = value < from.size() ? from[value] : nullptr;
        if (!inst || inst->code != 2 || inst->args.size() != 2 || deep > 16) return whole;
        const Line a = line(inst->args[0], from, deep + 1), b = line(inst->args[1], from, deep + 1);
        if (inst->opcode == 0 && (a.base == NONE || b.base == NONE || a.base == b.base)) return { a.base == NONE ? b.base : a.base, a.scale + b.scale, a.add + b.add };
        if (inst->opcode == 2 && b.base == NONE) return { a.base, a.scale * b.add, a.add * b.add };
        if (inst->opcode == 2 && a.base == NONE) return { b.base, b.scale * a.add, b.add * a.add };
        if (inst->opcode == 7 && b.base == NONE && b.add < 32) return { a.base, a.scale << b.add, a.add << b.add };
        if (inst->opcode == 11 && b.base == NONE && a.base != NONE && !a.add && b.add < (a.scale & -a.scale)) return { a.base, a.scale, b.add }; // 或上低位：等于加
        return whole;
    }
    // 着色器里 HLSL 的「把常量缓冲里的一整个结构抄成局部变量，再按下标取」，dxc 照样翻成一个圈：一格一格抄进局部数组。
    // Metal 那边按下标取的局部数组在线程的栈内存里，每个像素、每个线程都真抄一遍，用不用得上都抄（影之刃零的烟、雾：
    // 每个像素抄 162 个数，去掉以后这几趟快四成多）。写进去的每一格都是照同一个算法从同一块常量缓冲来的、别处不写、指针不作别用，
    // 那么读到的就是常量缓冲里的那一格，它在一次运行里又不变：不建数组，读的时候直接去拿。
    // 只认读以前一定已经整个抄满了的：那样去拿的每一格，原来的程序也读过。只抄了一部分的、有时候才抄的（圈在 if 里），
    // 换成直接去拿就会读到它本来不碰的地方：视图可能没有那么大，句柄可能根本是坏的，显卡缺页
    bool lifetime(const Inst &inst) const
    {
        const Value *callee = inst.code == 34 && inst.callee < m.values.size() ? &m.values[inst.callee] : nullptr;
        return callee && callee->kind == Value::Function && m.functions[callee->index].name.rfind("llvm.lifetime.", 0) == 0;
    }
    void find_copies()
    {
        std::vector<const Inst *> from(m.values.size(), nullptr);
        std::map<unsigned, std::vector<const Inst *>> stores; // 候选的数组 → 往里写的
        std::map<unsigned, std::vector<unsigned>> reads;      // 数组 → 在哪几块里读
        std::map<const Inst *, unsigned> where;               // 读、写的在哪一块
        for (unsigned b = 0; b < blocks.size(); b++)
            for (size_t i : blocks[b].insts)
                if (m.body[i].code == 44 || m.body[i].code == 20) where[&m.body[i]] = b;
        for (const Inst &inst : m.body) {
            if (inst.value < from.size()) from[inst.value] = &inst;
            const Type *pointer = inst.code == 19 ? m.type(inst.type) : nullptr, *array = pointer && pointer->kind == TypeKind::Pointer ? m.type(pointer->elems[0]) : nullptr;
            if (array && array->kind == TypeKind::Array && array->count > 1 && scalar_bits(array->elems[0]) == 32 && int_constant(inst.args[0]) == 1) stores[inst.value];
        }
        if (stores.empty()) return;
        std::map<unsigned, unsigned> marks; // 换成 i8* 的指针 → 哪个数组：只拿去给 llvm.lifetime 说从哪用到哪的不算别用（着色器模型 6.6 起）
        for (const Inst &inst : m.body)
            if (inst.code == 3 && inst.opcode == 11 && !inst.args.empty() && stores.count(inst.args[0])) marks[inst.value] = inst.args[0];
        for (const Inst &inst : m.body)
            if (inst.code == 43 && inst.args.size() == 3 && stores.count(inst.args[0]) && int_constant(inst.args[1]) == 0) copy_of[inst.value] = inst.args[0];
        for (const Inst &inst : m.body) {
            for (size_t k = 0; k < inst.args.size(); k++) {
                const auto cell = copy_of.find(inst.args[k]);
                const bool here = cell != copy_of.end(), store = here && inst.code == 44 && k == 0, load = here && inst.code == 20 && k == 0;
                const auto to = here ? stores.find(cell->second) : stores.end(); // 前面已经划掉的不再加回来
                if (store && to != stores.end()) to->second.push_back(&inst);
                if (load) copy_read.insert(cell->first), reads[cell->second].push_back(where[&inst]);
                if (here && !store && !load) stores.erase(cell->second); // 指针拿去做了别的
                if (!here && stores.count(inst.args[k]) && !(k == 0 && (copy_of.count(inst.value) || marks.count(inst.value)))) stores.erase(inst.args[k]);
                const auto mark = marks.find(inst.args[k]);
                if (mark != marks.end() && !lifetime(inst)) stores.erase(mark->second);
            }
        }
        std::set<unsigned> entry; // 函数一开头那一块里的值，后面哪里都看得到
        for (size_t i : blocks[0].insts) entry.insert(m.body[i].value);
        for (const auto &one : stores) {
            Copy found;
            found.count = m.type(m.type(m.type_of(one.first))->elems[0])->count;
            if (one.second.empty() || !copy_from(one.second, from, found) || !entry.count(found.source) || !entry.count(found.handle)) continue;
            const unsigned turning = where[one.second[0]]; // 抄的那一圈：只有一块，自己转回自己
            bool sure = true;
            for (const Inst *store : one.second) sure = sure && where[store] == turning;
            for (unsigned b : reads[one.first]) sure = sure && b != turning && dom.above(turning, b);
            if (sure && copies_all(found, turning, from)) copies[one.first] = found;
        }
        for (auto at = copy_of.begin(); at != copy_of.end();) at = copies.count(at->second) ? std::next(at) : copy_of.erase(at);
    }
    // 局部数组在函数开头一格一格填常数、后面按动态下标读：微软的编译器自己会挪成常量表，别家（Mesa）原样留着。不能照着翻成
    // 「先清零、再一格一格填」：苹果的着色器编译器会把整张收成常量，收的时候丢掉后面的格子，读出来是 0（macOS 27.2.1、M2 Max，
    // int 90 格起就有，着色器里别的东西多的时候 78 格也有）。填的数写进初值就没事（2 到 300 格、几种类型、几种填法都量过）；
    // 填完再没人写的，整张放到程序级当常量，线程也就不用在自己的栈里留一份、每回填一遍
    void find_tables()
    {
        if (blocks.empty() || !blocks[0].pred.empty()) return;
        std::map<unsigned, std::pair<unsigned, uint64_t>> cell_of; // 指到里面的指针 → 哪个数组、第几格（动态的是 NONE）
        std::map<unsigned, unsigned> marks;                        // 换成 i8* 只给 llvm.lifetime 用的
        for (const Inst &inst : m.body) {
            const Type *to = inst.code == 19 ? m.type(inst.type) : nullptr, *array = to && to->kind == TypeKind::Pointer ? m.type(to->elems[0]) : nullptr;
            if (array && array->kind == TypeKind::Array && array->count && array->count <= 65536 && scalar_bits(array->elems[0]) && int_constant(inst.args[0]) == 1 && !copies.count(inst.value))
                tables[inst.value].count = array->count;
        }
        if (tables.empty()) return;
        for (const Inst &inst : m.body) {
            if (inst.args.empty() || !tables.count(inst.args[0])) continue;
            if (inst.code == 3 && inst.opcode == 11) marks[inst.value] = inst.args[0];
            if (inst.code == 43 && inst.args.size() == 3 && int_constant(inst.args[1]) == 0) cell_of[inst.value] = { inst.args[0], int_constant(inst.args[2]) };
        }
        for (const Inst &inst : m.body) // 指针还拿去做了别的，就不碰
            for (size_t k = 0; k < inst.args.size(); k++) {
                const auto cell = cell_of.find(inst.args[k]);
                const auto mark = marks.find(inst.args[k]);
                if (cell != cell_of.end() && !(k == 0 && (inst.code == 44 || inst.code == 20))) tables.erase(cell->second.first);
                if (mark != marks.end() && !lifetime(inst)) tables.erase(mark->second);
                if (tables.count(inst.args[k]) && !(k == 0 && (cell_of.count(inst.value) || marks.count(inst.value)))) tables.erase(inst.args[k]);
            }
        std::set<unsigned> settled;                       // 已经读过、按动态下标写过的：后面再填的次序不能动
        std::set<std::pair<unsigned, uint64_t>> kept;     // 这一格留着一个写没动：后面再填这一格的也得留着
        for (size_t i : blocks[0].insts) {
            const Inst &inst = m.body[i];
            const auto cell = (inst.code == 44 || inst.code == 20) ? cell_of.find(inst.args[0]) : cell_of.end();
            const auto table = cell != cell_of.end() ? tables.find(cell->second.first) : tables.end();
            if (table == tables.end()) continue;
            const uint64_t at = cell->second.second;
            if (inst.code == 20 || at >= table->second.count) settled.insert(table->first);
            if (inst.code == 20 || settled.count(table->first)) continue;
            const Constant *c = m.constant(inst.args[1]);
            const bool plain = c && (c->kind == Constant::Int || c->kind == Constant::Float || c->kind == Constant::Null);
            if (plain && !kept.count(cell->second)) table->second.cells[at] = inst.args[1], laid.insert(&inst);
            else kept.insert(cell->second);
        }
        for (const Inst &inst : m.body) {
            const auto cell = inst.code == 44 ? cell_of.find(inst.args[0]) : cell_of.end();
            const auto table = cell != cell_of.end() ? tables.find(cell->second.first) : tables.end();
            if (table != tables.end() && !laid.count(&inst)) table->second.fixed = false;
        }
        for (auto at = tables.begin(); at != tables.end();) at = at->second.cells.empty() ? tables.erase(at) : std::next(at);
    }
    std::string table_text(const Table &table)
    {
        std::string list;
        uint64_t next = 0;
        for (const auto &cell : table.cells) {
            if ((table_items += cell.first - next + 1) > 1u << 22) { // 坏输入：几千个大数组，各在最后一格写一个数
                missing("常数表太大");
                return ";\n";
            }
            for (; next < cell.first; next++) list += "0, ";
            list += name(cell.second) + ", ", next++;
        }
        list.resize(list.size() - 2);
        return " = {" + list + "};\n";
    }
    // 这一圈转完，是不是每一格都写到了：照它的初值、步子、条件走一遍
    bool copies_all(const Copy &found, unsigned turning, const std::vector<const Inst *> &from) const
    {
        const auto made = [&](unsigned v, unsigned code) { return v < from.size() && from[v] && from[v]->code == code ? from[v] : nullptr; };
        const Inst *turn = made(found.turn, 16), &last = m.body[blocks[turning].insts.back()];
        if (!turn || turn->args.size() != 2 || last.code != 11 || last.args.size() != 1 || last.extra.size() != 2) return false;
        const Inst *test = made(last.args[0], 28);
        if (!test || (last.extra[0] == turning) == (last.extra[1] == turning)) return false;
        const size_t start = int_constant(turn->args[0]) != NONE ? 0 : 1;
        const Line next = line(turn->args[1 - start], from), a = line(test->args[0], from), b = line(test->args[1], from);
        if (int_constant(turn->args[start]) == NONE || next.base != found.turn || (a.base != NONE && a.base != found.turn) || (b.base != NONE && b.base != found.turn)) return false;
        std::vector<bool> written((found.count + found.stride - 1) / found.stride, false);
        size_t left = written.size();
        uint32_t i = (uint32_t)int_constant(turn->args[start]);
        for (size_t turns = 0; turns <= written.size() * 2; turns++, i = i * next.scale + next.add) {
            if (i < written.size() && !written[i]) written[i] = true, left--;
            const uint32_t x = i * a.scale + a.add, y = i * b.scale + b.add;
            bool yes;
            switch (test->opcode) { // LLVM 的比较号
            case 32: yes = x == y; break;
            case 33: yes = x != y; break;
            case 34: yes = x > y; break;
            case 35: yes = x >= y; break;
            case 36: yes = x < y; break;
            case 37: yes = x <= y; break;
            case 38: yes = (int32_t)x > (int32_t)y; break;
            case 39: yes = (int32_t)x >= (int32_t)y; break;
            case 40: yes = (int32_t)x < (int32_t)y; break;
            case 41: yes = (int32_t)x <= (int32_t)y; break;
            default: return false;
            }
            if (last.extra[yes ? 0 : 1] != turning) return !left;
        }
        return false;
    }
    bool copy_from(const std::vector<const Inst *> &stores, const std::vector<const Inst *> &from, Copy &found)
    {
        const auto made = [&](unsigned v, unsigned code) { return v < from.size() && from[v] && from[v]->code == code ? from[v] : nullptr; };
        std::map<uint32_t, uint32_t> cells; // 每转抄的第几格 → 常量缓冲里第几个数（从那一转的头一行数起）
        Line place, row;
        for (const Inst *store : stores) {
            const Line to = line(from[store->args[0]]->args[2], from);
            unsigned value = store->args[1];
            if (const Inst *cast = made(value, 3)) { // 整数当浮点看，位不变
                if (cast->opcode != 11) return false;
                value = cast->args[0];
            }
            const Inst *part = made(value, 26), *load = part && part->extra.size() == 1 && part->extra[0] < 4 ? made(part->args[0], 34) : nullptr;
            if (!load || load->args.size() != 3 || int_constant(load->args[0]) != 59 || scalar_bits(part->type) != 32) return false;
            // 句柄先在开头取、用的地方再标一次样子（216）：最初取的是同一个就是同一块。从描述符堆里取的（218）标过样子才知道是什么，用标过的
            unsigned handle = load->args[1], source = handle;
            for (const Inst *mark = made(source, 34); mark && mark->args.size() > 1 && int_constant(mark->args[0]) == 216; mark = made(source, 34)) source = mark->args[1];
            const Inst *taken = made(source, 34);
            if (taken && !taken->args.empty() && (int_constant(taken->args[0]) == 57 || int_constant(taken->args[0]) == 217)) handle = source;
            else if (!taken || taken->args.empty() || int_constant(taken->args[0]) != 218) return false;
            const Line of = line(load->args[2], from);
            if (to.base == NONE || of.base != to.base || !to.scale || to.scale > 64 || !of.scale || of.scale > 64 || of.add > 65536 || to.add >= to.scale) return false;
            if (store != stores[0] && (to.base != place.base || to.scale != place.scale || of.scale != row.scale || source != found.source)) return false;
            if (store == stores[0]) found.handle = handle, found.source = source;
            place = to, row = of;
            if (!cells.insert({ to.add, of.add * 4 + (uint32_t)part->extra[0] }).second) return false;
        }
        if (cells.size() != place.scale) return false; // 每转抄的那几格里有没写到的
        const uint32_t first = cells[0];
        for (const auto &cell : cells)
            if (cell.second != first + cell.first) return false;
        found.stride = place.scale, found.step = row.scale, found.row = first / 4, found.column = first % 4;
        if (found.stride == 4 * found.step ? found.column != 0 : found.column + found.stride > 4) return false;
        found.turn = place.base;
        return true;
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
            if (copies.count(inst.value)) return;
            std::string var = "a" + std::to_string(inst.value);
            const auto table = tables.find(inst.value);
            if (table == tables.end()) prologue += "    " + declarator(pt->elems[0], var) + " = {};\n";
            else (table->second.fixed ? program_scope : prologue) += (table->second.fixed ? "constant " : "    ") + declarator(pt->elems[0], var) + table_text(table->second);
            pointers[inst.value] = var;
            return;
        }
        case 43: { // GEP
            std::string expr;
            if (copy_of.count(inst.value)) {
                if (copy_read.count(inst.value)) pointers[inst.value] = copied(copies[copy_of[inst.value]], inst);
                return;
            }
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
            if (copy_of.count(inst.args[0]) || laid.count(&inst)) return;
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
            if (inst.code != 34 || inst.args.size() < 5 || inst.value != NONE) continue;
            const uint64_t op = int_constant(inst.args[0]); // StoreOutput(5, 编号, 行, 列, 值)、StorePatchConstant(106, …)：一个函数里只会有一种
            if (op != 5 && op != 106) continue;
            const Element *e = element(op == 5 ? s.outputs : s.constants, int_constant(inst.args[1]));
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
        blocks.assign(1, Block()); // 只有一块：照样要看谁写完马上自己读
        for (size_t i = 0; i < m.body.size(); i++) blocks[0].insts.push_back(i);
        find_tables();
        find_stale();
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
    // 一条线程自己在一张可读写纹理（类型缓冲也是纹理）上的先后。D3D 保证照程序写的来，Metal 不保证（探针 usual_own_*、last_own_turns，每种都放大到几千万次以上量过）：
    //   写了再读、再做原子：不隔回回是旧的，隔一道 fence() 就好。连着写两次不乱
    //   读了再写、再做原子：写会跑到读前头（一万次里几次），隔一道 fence()
    //   做了 32 位原子再读、再写：答回来的数当场判一下（显卡就得等它做完），再隔 fence()，纹理声明成 coherent。不判的，设备一级的栅栏也拦不全，百万次里错几次；不声明的回回是旧的。
    //     用原子读（atomic_load）也行，可是它读不到平常写的，不能用
    //   做了 64 位取大取小再读、再写：它不答原值，什么栅栏都不知道它做完没有，写完看着，看到了再往下走。后面要写的先看一眼：格子里的数本来就够大，一看就当看到了，拦不住
    //   原子接原子不乱。结构化缓冲、字节缓冲没有这些事
    // 默认当是同一格、都要隔；只有证得出来的不隔（以前反过来，只隔认得出来的，审查挑一遍就多一种漏的）：
    //   两格的坐标、第几个资源里有一样是不同的常量；要写的数就是拿读到的算出来的（carries），它自己会等（多一道 fence 在很紧的「读、改、写回去」里要多花三成到一倍半），
    //   等的只是它自己、最近的那一次：循环里前几圈的、别的线程隔着组屏障做的不算；
    //   只为省事先看一眼的（only_a_look）：看到旧的顶多白做一次
    std::set<const Inst *> stale, asked, settles, wary; // 前面要隔 fence；答的当场判一下；写完看着；写以前也看一眼
    std::set<unsigned> coherent_handles;                // 要声明成 coherent 的：句柄（值的编号），和已经翻出来的名字
    std::set<std::string> coherent;
    bool coherent_cell = false;                         // 正在给描述符格子里的一张写声明，它要不要
    struct Own { // 一次读、写、原子碰的是哪张、哪一格
        enum What { READ, WRITE, TURN, WIDE, BARRIER } what = READ; // TURN、WIDE：32 位、64 位的原子；BARRIER：同步一组线程的
        const Inst *inst = nullptr;
        unsigned block = 0;
        std::vector<uint64_t> set; // 哪个资源（一排的、整个描述符堆算一个）
        unsigned index = NONE;     // 一排里、堆里的第几个（值的编号）；只有一个的是 NONE
        unsigned at[3] = { NONE, NONE, NONE };
        bool offset = false;       // 坐标上还加了偏移
    };
    // 句柄是哪个可读写纹理的；别的答 false
    bool own_texture(unsigned value, Own &own)
    {
        const Constant *props = nullptr;
        const Inst *from = made(value);
        for (; from && from->code == 34 && from->args.size() > 2 && int_constant(from->args[0]) == 216; from = made(from->args[1])) props = m.constant(from->args[2]);
        if (!from || from->code != 34 || from->args.size() < 3) return false;
        const uint64_t op = int_constant(from->args[0]);
        if (op == 218) {
            const uint64_t look = props && props->kind == Constant::Aggregate && !props->elems.empty() ? int_constant((unsigned)props->elems[0]) : NONE;
            own.set = { op }, own.index = from->args[1];
            return look != NONE && (look & 0x1000) && (look & 0xff) != 11 && (look & 0xff) != 12;
        }
        if (op != 57 && op != 217) return false;
        const Constant *bind = op == 217 ? m.constant(from->args[1]) : nullptr;
        const auto field = [&](size_t k) { return bind && bind->kind == Constant::Aggregate && bind->elems.size() == 4 ? int_constant((unsigned)bind->elems[k]) : 0; };
        for (const Resource &r : s.resources) {
            if (r.part || r.counter || r.cls != CLASS_UAV) continue;
            if (op == 57 ? int_constant(from->args[1]) != r.cls || int_constant(from->args[2]) != r.id : field(3) != r.cls || field(2) != r.space || field(0) != r.lower) continue;
            own.set = { r.cls, r.id };
            own.index = r.single() ? NONE : from->args[op == 57 ? 3 : 2];
            return !r.buffer;
        }
        return false;
    }
    bool differ(unsigned a, unsigned b) const { return a != NONE && b != NONE && m.constant(a) && m.constant(b) && int_constant(a) != int_constant(b); } // 两个不同的常量
    bool same_resource(const Own &a, const Own &b) const { return a.set == b.set && !differ(a.index, b.index); } // 看不出来的当是
    // 这条指令的答案是不是非等参数到了才算得出来。认得的才算，别的一律当不靠：编译器看得出来是几的会折成常数，写就不等那次读了
    // （x >= 0u、x % 1、x & 0、取大取小夹成一个数……。以前一样样列「会折掉的」，审查挑一遍就多一种漏的）
    enum { COMMUTES_WIDE = 16 }; // 64 位的原子在 Shader::commutes 里另占一组号
    // 加、减、异或（EITHER）还要看另一边：两边都可能沾着同一次读的，消得掉（x - x、mad(x, -1, 5) + x），不算
    enum class Carry { NOTHING, ONE, EITHER, PICK };
    Carry carries(const Inst &inst) const
    {
        if (inst.args.empty()) return Carry::NOTHING;
        if (inst.code == 26 || inst.code == 3) return Carry::ONE; // 取一个分量、换类型
        if (inst.code == 29) return inst.args.size() == 3 ? Carry::PICK : Carry::NOTHING;
        if (inst.code != 2 || inst.args.size() != 2) return Carry::NOTHING;
        const auto odd = [&](unsigned v) { // 0、无穷、NaN：和它们算出来是定死的。看指数那几位是不是全 0、全 1
            const Constant *c = m.constant(v);
            const Type *type = m.type(m.type_of(v));
            if (!c || c->kind != Constant::Float || !type) return false;
            const unsigned low = type->kind == TypeKind::Half ? 10 : type->kind == TypeKind::Float ? 23 : 52, full = type->kind == TypeKind::Half ? 31 : type->kind == TypeKind::Float ? 255 : 2047;
            const int power = (int)((c->bits >> low) & full) - (int)(full / 2);
            return power < -32 || power > 32; // 太大太小的也是：几个常数会先合在一起，合出 0、无穷来
        };
        if (inst.opcode == 0 || inst.opcode == 1 || inst.opcode == 12) return odd(inst.args[0]) || odd(inst.args[1]) ? Carry::NOTHING : Carry::EITHER; // 加、减、异或
        return Carry::NOTHING; // 乘的都不算：整数乘 65536 两回是 0，小数连乘几个很小的也是
    }
    // 这个值可能是从内存里读回来的，前面存进去的是什么不知道
    bool from_memory(const Inst &inst)
    {
        if (inst.code != 34) return !(inst.code == 2 || inst.code == 3 || inst.code == 16 || inst.code == 26 || inst.code == 28 || inst.code == 29 || inst.code == 43);
        const uint64_t op = inst.args.size() > 1 ? int_constant(inst.args[0]) : NONE;
        Own own;
        return (op == 68 || op == 139) && !own_texture(inst.args[1], own) && !own.set.empty();
    }
    void find_stale()
    {
        makers.assign(m.values.size(), nullptr);
        for (const Inst &inst : m.body)
            if (inst.value < makers.size()) makers[inst.value] = &inst;
        std::vector<Own> steps;
        std::vector<std::vector<size_t>> run(blocks.size()); // 每一块依次有哪几步
        bool any = false, together = shared_far; // together：线程之间可能等过。写明全局一致的常常只靠原子数一下
        for (unsigned b = 0; b < blocks.size(); b++)
            for (size_t i : blocks[b].insts) {
                const Inst &inst = m.body[i];
                if (inst.code != 34 || inst.args.size() < 2) continue;
                const uint64_t op = int_constant(inst.args[0]);
                Own own;
                own.inst = &inst, own.block = b;
                if (op == 80) {
                    const uint64_t mode = int_constant(inst.args[1]);
                    together |= (mode & 7) != 0; // 栅栏和等齐可能分两句写；只隔栅栏、再拿计数器数到齐了没有的也有
                    if (mode == NONE || !(mode & 1) || !(mode & 6)) continue;
                    own.what = Own::BARRIER;
                } else {
                    if ((op < 66 || op > 69) && op != 78 && op != 79) continue;
                    own.what = op == 66 || op == 68 ? Own::READ : op == 67 || op == 69 ? Own::WRITE : type_name(inst.type) == "long" ? Own::WIDE : Own::TURN;
                    if (!own_texture(inst.args[1], own)) continue;
                    const size_t first = op == 66 || op == 78 ? 3 : 2, count = op == 68 || op == 69 ? 1 : 3;
                    for (size_t k = 0; k < count && first + k < inst.args.size(); k++)
                        if (!is_undef(inst.args[first + k])) own.at[k] = inst.args[first + k];
                    for (size_t k = 6; op == 66 && k < std::min<size_t>(inst.args.size(), 9); k++) own.offset |= !is_undef(inst.args[k]) && int_constant(inst.args[k]) != 0;
                    any |= own.what != Own::READ;
                }
                run[b].push_back(steps.size());
                steps.push_back(own);
            }
        if (!any) return;
        const size_t n = steps.size(), words = (n + 63) / 64;
        if (n > 4096) { // 正经的着色器没有这么多步，下面的表是步数的平方：不证了，都隔
            for (const Own &own : steps) {
                if (own.what == Own::BARRIER) continue;
                stale.insert(own.inst);
                if (own.what == Own::TURN) asked.insert(own.inst);
                if (own.what == Own::WIDE) settles.insert(own.inst), wary.insert(own.inst);
            }
            declare_coherent(steps);
            return;
        }
        typedef std::vector<uint64_t> Bits; // 一步一位
        const auto has = [](const uint64_t *bits, size_t i) { return bits[i / 64] >> (i % 64) & 1; };
        const auto same_cell = [&](const Own &a, const Own &b) { return !(differ(a.at[0], b.at[0]) || differ(a.at[1], b.at[1]) || differ(a.at[2], b.at[2])) || a.offset || b.offset; };
        std::vector<Bits> clash(n, Bits(words)); // 可能碰同一格的
        for (size_t i = 0; i < n; i++)
            for (size_t j = i; j < n; j++)
                if (steps[i].what != Own::BARRIER && steps[j].what != Own::BARRIER && same_resource(steps[i], steps[j]) && same_cell(steps[i], steps[j])) clash[i][j / 64] |= 1ull << (j % 64), clash[j][i / 64] |= 1ull << (i % 64);

        // 每个值是拿哪几次读、原子的答案算出来的：非用不可的才算，认得的几种才往下传（carries）。选一个的（选择、PHI）要两边都用得着：走另一边来的时候没人等它
        // 大得离谱的（值的个数乘步数，16 MB 放不下）、转了 64 圈还没定下来的不证，都隔
        bool prove = m.values.size() * words <= 2u << 20;
        Bits needs(prove ? m.values.size() * words : 0, ~0ull);
        const auto of = [&](unsigned v) { return needs.data() + v * words; };
        for (unsigned v = 0; v < m.values.size() && prove; v++)
            if (!made(v)) std::fill(of(v), of(v) + words, 0);
        std::unordered_map<const Inst *, size_t> step_of;
        for (size_t i = 0; i < n; i++) step_of[steps[i].inst] = i;
        // 可能沾着哪几次读：随便怎么算出来的都算。同一格读两次，编译器会并成一次，所以沾着一次就是沾着碰同一格的每一次
        Bits may(prove ? m.values.size() * words : 0);
        const auto maybe = [&](unsigned v) { return may.data() + v * words; };
        bool more = prove;
        for (int round = 0; more && round < 64; round++) {
            more = false;
            for (const Inst &inst : m.body) {
                if (inst.value >= m.values.size()) continue;
                const auto own = step_of.find(&inst);
                const bool unknown = from_memory(inst);
                for (size_t w = 0; w < words; w++) {
                    uint64_t bits = unknown ? ~0ull : own != step_of.end() ? clash[own->second][w] : 0;
                    for (unsigned a : inst.args)
                        if (a < m.values.size()) bits |= maybe(a)[w];
                    if (maybe(inst.value)[w] != bits) maybe(inst.value)[w] = bits, more = true;
                }
            }
        }
        if (more) prove = false;
        more = prove;
        for (int round = 0; more && round < 64; round++) {
            more = false;
            for (const Inst &inst : m.body) {
                if (inst.value >= m.values.size()) continue;
                const auto own = step_of.find(&inst);
                const Carry how = carries(inst);
                for (size_t w = 0; w < words; w++) {
                    uint64_t bits = inst.code == 16 ? ~0ull : 0;
                    const auto arg = [&](size_t k) { return inst.args[k] < m.values.size() ? of(inst.args[k])[w] : 0; };
                    if (inst.code == 16) for (size_t k = 0; k < inst.args.size(); k++) bits &= arg(k);
                    else if (how == Carry::PICK) bits = arg(1) & arg(2); // [条件, 真, 假]。条件不算：两边一样的会折掉
                    else if (how == Carry::ONE) bits = arg(0);
                    else if (how == Carry::EITHER) {
                        const auto taint = [&](size_t k) { return inst.args[k] < m.values.size() ? maybe(inst.args[k])[w] : 0; };
                        bits = (arg(0) & ~taint(1)) | (arg(1) & ~taint(0));
                    }
                    if (own != step_of.end() && own->second / 64 == w) bits |= 1ull << (own->second % 64);
                    if (of(inst.value)[w] != bits) of(inst.value)[w] = bits, more = true;
                }
            }
        }
        if (more) prove = false;
        // 取大、取小在同一张上混着做：写以前看的那一眼会拿旧的当「已经够小了」，把该做的跳过去。这种的每一个都先等前一个落地
        for (size_t i = 0; i < n; i++)
            for (size_t j = 0; j < n && steps[i].what == Own::WIDE; j++)
                if (steps[j].what == Own::WIDE && int_constant(steps[i].inst->args[2]) != int_constant(steps[j].inst->args[2]) && same_resource(steps[i], steps[j])) settles.insert(steps[i].inst), wary.insert(steps[i].inst);
        std::vector<char> looped(blocks.size());
        for (const std::set<unsigned> &round : loop_body)
            for (unsigned b : round) looped[b] = 1;
        const auto waits = [&](const Own &own, size_t i) {
            const Own &old = steps[i];
            // 当 64 位看的，四个分量只有头两个真写进去，靠的要是后两个就白等了
            if (std::any_of(steps.begin(), steps.end(), [&](const Own &one) { return one.what == Own::WIDE && same_resource(one, own); })) return false;
            if (!prove || (looped[old.block] && old.block != own.block) || (old.what == Own::TURN && together)) return false;
            return std::any_of(own.inst->args.begin(), own.inst->args.end(), [&](unsigned a) { return a < m.values.size() && has(of(a), i); });
        };

        // 只为省事先看一眼的：碰这张的全是同一种取大（取小），看的和写的坐标是同一个值
        std::vector<char> look(n);
        for (size_t i = 0; i < n; i++) {
            if (steps[i].what != Own::READ || steps[i].offset || steps[i].inst->value == NONE) continue;
            unsigned kind = NONE;
            bool alike = true;
            for (size_t j = 0; j < n && alike; j++) {
                if (steps[j].what == Own::READ || steps[j].what == Own::BARRIER || !same_resource(steps[i], steps[j])) continue;
                const unsigned one = int_constant(steps[j].inst->args[0]) == 78 ? (unsigned)int_constant(steps[j].inst->args[2]) : NONE;
                alike = one >= 4 && one <= 7 && (kind == NONE || kind == one);
                kind = one;
            }
            look[i] = alike && kind != NONE && only_a_look(steps[i].inst->value, kind, true, [&](const Inst &inst) {
                const auto at = step_of.find(&inst);
                return at != step_of.end() && steps[at->second].what != Own::READ && steps[at->second].set == steps[i].set && steps[at->second].index == steps[i].index && std::equal(steps[i].at, steps[i].at + 3, steps[at->second].at);
            });
        }

        // 一道 fence 管的是眼前这个句柄指的那张：只有一张的、第几个是同一个常量的，那几步就都了结了。第几个是同一个值的，在循环里可能每一圈指的不是同一张
        const auto covers = [&](const Own &own, const Own &old) {
            return own.index == NONE || (old.index != NONE && m.constant(own.index) && m.constant(old.index)) || (own.index == old.index && !looped[own.block] && !looped[old.block]);
        };
        // 沿控制流往前推还悬着的那几步。两条路有一条悬着就算悬着
        std::vector<Bits> before(blocks.size(), Bits(words));
        std::vector<char> queued(blocks.size(), 1);
        std::vector<unsigned> queue;
        for (size_t b = blocks.size(); b-- > 0;) queue.push_back((unsigned)b);
        while (!queue.empty()) {
            const unsigned b = queue.back();
            queue.pop_back(), queued[b] = 0;
            Bits loose = before[b];
            for (size_t j : run[b]) {
                const Own &own = steps[j];
                if (own.what == Own::BARRIER) { // 自己的原子不算：别人的也要这么等，见 usual_again
                    for (size_t i = 0; i < n; i++)
                        if (steps[i].what == Own::READ || steps[i].what == Own::WRITE) loose[i / 64] &= ~(1ull << (i % 64));
                    continue;
                }
                std::vector<size_t> done; // 隔了就了结的。64 位的后面只读过还不算：看着的那一眼可能看的是本来就有的，要碰到写才知道得先看一眼
                bool land = false;
                for (size_t w = 0; w < words && !look[j]; w++)
                    for (uint64_t rest = loose[w] & clash[j][w]; rest; rest &= rest - 1) {
                        const size_t i = w * 64 + (size_t)__builtin_ctzll(rest);
                        const bool atomic = steps[i].what == Own::TURN || steps[i].what == Own::WIDE;
                        if (atomic && (own.what == Own::TURN || own.what == Own::WIDE)) continue;
                        if (covers(own, steps[i])) done.push_back(i);
                        if (steps[i].what == Own::READ ? own.what == Own::READ || waits(own, i) : steps[i].what == Own::WRITE ? own.what == Own::WRITE : steps[i].what == Own::TURN && own.what == Own::WRITE && waits(own, i)) continue;
                        land = true;
                        if (steps[i].what == Own::TURN) asked.insert(steps[i].inst);
                        if (steps[i].what == Own::WIDE) settles.insert(steps[i].inst);
                        if (steps[i].what == Own::WIDE && own.what == Own::WRITE) wary.insert(steps[i].inst);
                    }
                if (land) {
                    stale.insert(own.inst);
                    for (size_t i : done)
                        if (steps[i].what == Own::READ || steps[i].what == Own::WRITE || asked.count(steps[i].inst) || wary.count(steps[i].inst)) loose[i / 64] &= ~(1ull << (i % 64));
                }
                if (!look[j]) loose[j / 64] |= 1ull << (j % 64);
            }
            for (unsigned q : blocks[b].succ) {
                bool grew = false;
                for (size_t w = 0; w < words; w++) grew |= (loose[w] & ~before[q][w]) != 0, before[q][w] |= loose[w];
                if (grew && !queued[q]) queued[q] = 1, queue.push_back(q);
            }
        }
        declare_coherent(steps);
    }
    void declare_coherent(const std::vector<Own> &steps)
    {
        for (const Inst &inst : m.body) { // 同一张可能有好几个句柄，要声明就都声明
            Own one;
            if (inst.value == NONE || inst.code != 34 || inst.args.empty()) continue;
            const uint64_t op = int_constant(inst.args[0]);
            if ((op != 57 && op != 216 && op != 217) || !own_texture(inst.value, one)) continue;
            if (std::any_of(steps.begin(), steps.end(), [&](const Own &own) { return (asked.count(own.inst) || settles.count(own.inst)) && same_resource(own, one); })) coherent_handles.insert(inst.value);
        }
    }
    void land(const Resource &r, const Inst &inst) // 碰一张可读写纹理以前：要声明成 coherent 的记下，要隔的隔一道
    {
        if (r.cls != CLASS_UAV || r.buffer) return;
        if (coherent_handles.count(inst.args[1])) coherent.insert(resource_name(r));
        if (stale.count(&inst) || waited(inst.value, r)) body += "    " + resource_name(r) + ".fence();\n";
    }
    // 以 h 开头的循环里，每圈都不一样、不会转回来的整数：每圈往一个方向加一个写死的数的（i++），和拿它加圈外的数、乘写死的数、左移算出来的。
    // 拿它当地址的读，哪一圈读的都不是读过的格子。证不出来的（i % 8、有时才加的、两个都在变的数相加）不算
    std::set<unsigned> walking(unsigned h, const std::unordered_map<unsigned, const Inst *> &makes)
    {
        std::set<unsigned> found, inside; // inside：圈里算出来的
        for (unsigned b : loop_body[h])
            for (size_t i : blocks[b].insts) inside.insert(m.body[i].value);
        const auto whole = [&](unsigned v) { // 写死的整数，不是 0
            const Constant *c = m.constant(v);
            return c && c->kind == Constant::Int && c->bits ? c : nullptr;
        };
        for (size_t i : blocks[h].insts) {
            const Inst &phi = m.body[i];
            if (phi.code != 16) continue;
            std::vector<unsigned> left;
            for (size_t k = 0; k < phi.args.size() && k < phi.extra.size(); k++)
                if (loop_body[h].count((unsigned)phi.extra[k])) left.push_back(phi.args[k]); // 从圈里转回来的
            bool moves = !left.empty();
            int way = 0; // 往哪边走：几条路加的数不一样也行，方向要一样
            std::set<unsigned> seen;
            while (moves && !left.empty()) {
                const unsigned v = left.back();
                left.pop_back();
                if (!seen.insert(v).second) continue;
                const auto at = makes.find(v);
                if (at == makes.end() || v == phi.value) moves = false;
                else if (at->second->code == 16) left.insert(left.end(), at->second->args.begin(), at->second->args.end());
                else {
                    const Inst &step = *at->second;
                    const bool sum = step.code == 2 && step.args.size() > 1 && step.opcode < 2;
                    const size_t with = sum && step.args[0] == phi.value ? 1 : 0;
                    const Constant *by = sum && step.args[1 - with] == phi.value && (with || step.opcode == 0) ? whole(step.args[with]) : nullptr;
                    const int to = by ? ((int32_t)by->bits < 0) == (step.opcode == 1) ? 1 : -1 : 0;
                    moves = by && (!way || way == to);
                    way = to;
                }
            }
            if (moves) found.insert(phi.value);
        }
        for (size_t before = 0; !found.empty() && before != found.size();) {
            before = found.size();
            for (unsigned b : loop_body[h])
                for (size_t i : blocks[b].insts) {
                    const Inst &inst = m.body[i];
                    const auto walks = [&](size_t k) { return found.count(inst.args[k]) != 0; };
                    const auto still = [&](size_t k) { return !inside.count(inst.args[k]); };
                    if (inst.value == NONE || inst.args.empty()) continue;
                    bool good = false;
                    if (inst.code == 2 && inst.args.size() > 1) {
                        if (inst.opcode < 2) good = (walks(0) && still(1)) || (still(0) && walks(1));
                        else if (inst.opcode == 2) good = (walks(0) && whole(inst.args[1])) || (whole(inst.args[0]) && walks(1));
                        else if (inst.opcode == 7) good = walks(0) && m.constant(inst.args[1]);
                        else if (inst.opcode == 11 && walks(0) && whole(inst.args[1])) { // 左移完或上低几位（4 * i | 1）
                            const auto at = makes.find(inst.args[0]);
                            const Constant *by = at != makes.end() && at->second->code == 2 && at->second->opcode == 7 ? m.constant(at->second->args[1]) : nullptr;
                            good = by && by->bits < 32 && whole(inst.args[1])->bits >> by->bits == 0;
                        }
                    } else if (inst.code == 34 && inst.args.size() > 3 && (int_constant(inst.args[0]) == 48 || int_constant(inst.args[0]) == 49)) // 乘加
                        good = (walks(1) && whole(inst.args[2]) && still(3)) || (still(1) && still(2) && walks(3));
                    if (good) found.insert(inst.value);
                }
        }
        return found;
    }
    void find_rereads()
    {
        std::unordered_map<unsigned, const Inst *> made;
        for (const Inst &inst : m.body)
            if (inst.value != NONE && inst.code == 34) made[inst.value] = &inst;
        auto source = [&](unsigned handle) { // 同一个资源可能取了几回句柄：拿取它的那一条的参数当名字
            auto at = made.find(handle);
            while (at != made.end() && at->second->args.size() > 1 && int_constant(at->second->args[0]) == 216) at = made.find(at->second->args[1]);
            return at == made.end() ? Args{ handle } : at->second->args;
        };
        std::unordered_map<unsigned, const Inst *> makes;
        for (const Inst &inst : m.body)
            if (inst.value != NONE) makes[inst.value] = &inst;
        for (unsigned h = 0; h < loop_body.size(); h++) {
            if (loop_body[h].empty()) continue;
            const std::set<unsigned> walked = walking(h, makes);
            for (unsigned b : loop_body[h]) // 每一层都看：里面那层走着读八格、外面那层等着的，外面每圈读的还是那八格
                for (size_t i : blocks[b].insts) {
                    const Inst &inst = m.body[i];
                    const uint64_t op = inst.code == 34 && !inst.args.empty() ? int_constant(inst.args[0]) : NONE;
                    if ((op == 66 || op == 68 || op == 139) && std::none_of(inst.args.begin() + 2, inst.args.end(), [&](unsigned a) { return walked.count(a) != 0; })) polls.insert(inst.value);
                }
        }
        for (const std::set<unsigned> &round : loop_body) {
            std::set<std::vector<unsigned>> changed;
            for (int turn = 0; turn < 2; turn++)
                for (unsigned b : round)
                    for (size_t i : blocks[b].insts) {
                        const Inst &inst = m.body[i];
                        if (inst.code != 34 || inst.args.size() < 2) continue;
                        const uint64_t op = int_constant(inst.args[0]);
                        if (!turn && (op == 78 || op == 79)) changed.insert(source(inst.args[1]));
                        if (turn && !changed.empty() && (op == 66 || op == 68 || op == 139) && changed.count(source(inst.args[1]))) rereads.insert(inst.value);
                    }
        }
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
    // 走到 to：循环头是 continue，循环出口是 break（好几个出口先记下第几个），汇合点什么都不写，别的接着写那一块
    std::string go(unsigned to, unsigned merge)
    {
        if (!loops.empty()) {
            const Loop &l = loops.back();
            if (to == l.header) return "    continue;\n";
            int k = index_of(l.exits, to);
            if (k >= 0) {
                if (switches) messy = true; // switch 里的 break 出不了循环
                if (l.exits.size() > 1) return "    kx" + std::to_string(l.header) + " = " + std::to_string(k) + ";\n    break;\n";
                return "    break;\n";
            }
        }
        if (loop_target(to)) messy = true; // 跳出不止一层循环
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
    // 控制流写成 if、switch、while。平常的写法（region）照后支配找两支在哪里汇合，写出来和原来的 HLSL 差不多；有的支提前走掉（return、break、
    // continue）时找不到汇合点，后面的块就得每支抄一遍，套几层就是几层的乘方：量过一个 40 KB 的着色器译文 6.5 MB，还有的翻到内存用光。
    // 所以数着多抄了几条，抄多了、或者这种写法表达不了（switch 里跳出循环、一次跳出两层），就整个改用 once() 那种写法
    bool messy = false;
    std::vector<unsigned> seen; // 每块写了几遍
    size_t again = 0;           // 写第二遍、第三遍的一共几条
    static constexpr size_t MOST_AGAIN = 100; // 抄一小段尾巴比记号便宜：游戏里 238 个这样的着色器，一条不许抄编 76 秒，许抄 100 条 65 秒，再多也不更快
    // 波操作：循环外的照抄，真 Windows 也是走不同路来的各算各的；循环里的它合起来算，不许抄（探针 last_join 几行）
    std::vector<char> waves;
    void find_waves()
    {
        waves.assign(blocks.size(), 0);
        for (size_t b = 0; b < blocks.size(); b++)
            for (size_t i : blocks[b].insts) {
                const Inst &inst = m.body[i];
                const uint64_t op = inst.code == 34 && !inst.args.empty() ? int_constant(inst.args[0]) : NONE;
                if (op == 110 || (op >= 113 && op <= 123) || op == 135 || op == 136 || op == 222) waves[b] = 1;
            }
    }
    unsigned nesting = 0;
    static constexpr unsigned MOST_NESTING = 64; // 苹果的编译器括号最多套 256 层
    struct Deeper {
        unsigned &n;
        explicit Deeper(unsigned &to) : n(to) { n++; }
        ~Deeper() { n--; }
    };
    // 从 b 写到 stop 为止（不含 stop）
    std::string region(unsigned b, unsigned stop, bool loop_entered = false)
    {
        std::string code;
        const Deeper deeper(nesting);
        if (nesting > MOST_NESTING) messy = true;
        while (b != NONE && b != stop && !messy) {
            if (!loop_entered && seen[b]++ && ((again += blocks[b].insts.size()) > MOST_AGAIN || (waves[b] && !loops.empty()))) {
                messy = true;
                break;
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
                messy = true;
                break;
            }
            code += block_text(b);
            const Inst &t = terminator(b);
            if (t.code == 10 || t.code == 15) return code; // RET、UNREACHABLE
            if (t.code == 11 && t.extra.size() == 1) { // 无条件跳
                unsigned to = (unsigned)t.extra[0];
                if (loop_target(to) || to == stop) return code + jump(b, to, stop);
                code += edge(b, to);
                b = to;
                continue;
            }
            unsigned merge = merge_of(b);
            if (merge != NONE && !in_loop(merge)) merge = NONE; // 汇合点在循环外：各支都以 break、continue、return 结束
            code += branch(b, [&](unsigned to) { return jump(b, to, merge); });
            if (merge == NONE || merge == stop) return code;
            if (!loops.empty() && merge == loops.back().header) return code; // 回到循环头：while 的末尾自己接着转
            b = merge;
        }
        return code;
    }
    // 一块自己的语句：PHI 从影子变量拿，返回也写上
    std::string block_text(unsigned b)
    {
        std::string code;
        for (size_t i : blocks[b].insts) {
            const Inst &phi = m.body[i];
            if (phi.code == 16) code += "    v" + std::to_string(phi.value) + " = p" + std::to_string(phi.value) + ";\n";
        }
        code += blocks[b].code;
        if (terminator(b).code == 10) code += s.stage == STAGE_COMPUTE || s.stage == STAGE_GEOMETRY || (s.stage == STAGE_HULL && options.part) ? "    return;\n" : "    return out;\n";
        return code;
    }
    // 条件跳、switch：arm(去哪一块) 答那一支里写什么
    template <class Arm> std::string branch(unsigned b, Arm arm)
    {
        const Inst &t = terminator(b);
        if (t.code == 11) { // 条件跳 [真, 假]
            const std::string a = arm((unsigned)t.extra[0]), c = arm((unsigned)t.extra[1]);
            return "    if (" + name(t.args[0]) + ") {\n" + indent(a, 1) + (c.empty() ? "    }\n" : "    } else {\n" + indent(c, 1) + "    }\n");
        }
        switches++; // SWITCH [默认, (值, 块)…]；条件多半是 32 位的，也有 16 位（几个相等比较合成的）、64 位的
        const std::string type = type_name(m.type_of(t.args[0])), which = type == "int" ? "as_type<int>(" + name(t.args[0]) + ")" : type == "long" ? name(t.args[0]) : "int(" + name(t.args[0]) + ")";
        std::string cases;
        std::set<uint64_t> written; // 去同一块的几种情况挨着写，那一块只写一遍
        for (size_t k = 1; k + 1 < t.extra.size(); k += 2) {
            if (!written.insert(t.extra[k + 1]).second) continue;
            std::string labels;
            for (size_t j = k; j + 1 < t.extra.size(); j += 2) {
                if (t.extra[j + 1] != t.extra[k + 1]) continue;
                uint64_t value = int_constant((unsigned)t.extra[j]);
                if (const Constant *c = m.constant((unsigned)t.extra[j]); !c || (c->kind != Constant::Int && c->kind != Constant::Null)) missing("switch 的情况不是常量");
                labels += (labels.empty() ? "    case " : ":\n    case ") + (type == "long" ? std::to_string((int64_t)value) + "l" : std::to_string(type == "short" ? (int)(int16_t)value : type == "bool" ? (int)(value & 1) : (int)(int32_t)value));
            }
            if (t.extra[k + 1] == t.extra[0]) labels += ":\n    default";
            cases += labels + ": {\n" + indent(arm((unsigned)t.extra[k + 1]), 1) + "    } break;\n";
        }
        if (!written.count(t.extra[0])) cases += "    default: {\n" + indent(arm((unsigned)t.extra[0]), 1) + "    } break;\n";
        switches--;
        return "    switch (" + which + ") {\n" + cases + "    }\n";
    }

    // 每块只写一遍的写法。走完一支就把接着去哪一块记进 kto，后面的块按逆后序排着，对上号才进：
    //     if (c) { …; kto = 5; } else { …; kto = 7; }
    //     if (kto == 5) { …; kto = 7; }
    //     if (kto == 7) { … }
    // 只有一条来路的块直接写在那条路里；好几条来路的挂在直接支配它的那块后面；从循环里出去的挂在循环后面。逆后序保证要去的总在后头
    // （回循环头除外，那是 while 接着转）。只剩一个去处时不用比，也不用记。支配树的写法见 Ramsey, Beyond Relooper（ICFP 2022）；
    // 那里靠跳出几层的 br，Metal 没有，所以记号
    struct Piece {
        std::string code;        // 还没定要不要记的去处写成一行 \x05<块号>
        std::set<unsigned> outs; // 走完可能要去哪几块
    };
    typedef std::set<std::pair<unsigned, unsigned>> Queue; // （逆后序，块）
    std::vector<unsigned> order;                            // 每块的逆后序，走不到的是 NONE
    std::vector<char> nested;                             // 写在它唯一那条来路里
    std::vector<Queue> hangs, after;                       // 挂在这块后面的；挂在这个循环后面的
    static void settle(std::string &code, bool needed) // 去处定下来：要比的写成赋值，不比的去掉
    {
        if (code.find('\x05') == std::string::npos) return;
        std::string made;
        made.reserve(code.size() + 64);
        for (size_t at = 0; at < code.size();) {
            const size_t mark = code.find('\x05', at);
            if (mark == std::string::npos) {
                made.append(code, at, std::string::npos);
                break;
            }
            const size_t line = code.rfind('\n', mark) + 1, end = code.find('\n', mark); // 缩进在记号前面；没有换行时 npos + 1 是 0
            made.append(code, at, (needed ? mark : line) - at);
            if (needed) made += "kto = " + code.substr(mark + 1, end - mark - 1) + ";\n";
            at = end + 1;
        }
        code.swap(made);
    }
    void follow(Piece &p, Queue &queue, Queue &late) // p 后面接着写排着的那些
    {
        while (!queue.empty()) {
            if (&queue != &late && (!late.empty() || nesting >= MOST_NESTING)) { // 太深；里面有挪到外面去写的，排在它后面的也得跟着出去
                late.insert(queue.begin(), queue.end());
                queue.clear();
                return;
            }
            const unsigned y = queue.begin()->second;
            queue.erase(queue.begin());
            if (!p.outs.count(y)) continue; // 走不到
            const bool only = p.outs.size() == 1;
            settle(p.code, !only);
            Piece q = write_once(y, late);
            p.code += only ? q.code : "    if (kto == " + std::to_string(y) + ") {\n" + indent(q.code, 1) + "    }\n";
            p.outs.erase(y);
            p.outs.insert(q.outs.begin(), q.outs.end());
        }
    }
    Piece write_once(unsigned b, Queue &late)
    {
        const Deeper deeper(nesting);
        if (loop_of_header[b] == NONE - 1) {
            Piece p = one_block(b, late);
            follow(p, hangs[b], late);
            return p;
        }
        if (loop_depth >= 32) {
            missing("循环套了三十多层");
            return {};
        }
        loop_depth++;
        Piece p = one_block(b, hangs[b]); // 循环里太深的挪到循环体这一层，不出循环
        follow(p, hangs[b], hangs[b]);
        loop_depth--;
        const bool turns = p.outs.size() == 1; // 只会回循环头（出去都是 return）
        settle(p.code, !turns);
        p.code = "    while (true) {\n" + indent(p.code, 1) + (turns ? "" : "        if (kto != " + std::to_string(b) + ") {\n            break;\n        }\n") + "    }\n";
        p.outs.erase(b);
        follow(p, after[b], late);
        return p;
    }
    Piece one_block(unsigned b, Queue &late)
    {
        Piece p = { block_text(b), {} };
        const Inst &t = terminator(b);
        if (t.code == 10 || t.code == 15) return p;
        const auto arm = [&](unsigned to) {
            std::string code = edge(b, to);
            const bool here = nested[to] && !dom.above(to, b); // 转回循环头的不算
            if (here && nesting < MOST_NESTING) {
                Piece q = write_once(to, late);
                p.outs.insert(q.outs.begin(), q.outs.end());
                return code + q.code;
            }
            if (here) late.insert({ order[to], to });
            p.outs.insert(to);
            return code + "    \x05" + std::to_string(to) + "\n";
        };
        if (t.code == 11 && t.extra.size() == 1) p.code += arm((unsigned)t.extra[0]);
        else p.code += branch(b, arm);
        return p;
    }
    unsigned loop_depth = 0;
    std::string once()
    {
        const size_t n = blocks.size();
        order.assign(n, NONE), nested.assign(n, 0), hangs.assign(n, {}), after.assign(n, {});
        // 逆后序；不用递归：块可能有几万个
        std::vector<std::pair<unsigned, size_t>> path = { { 0, 0 } };
        std::vector<char> visited(n, 0);
        std::vector<unsigned> post;
        visited[0] = 1;
        while (!path.empty()) {
            const unsigned b = path.back().first;
            if (path.back().second < blocks[b].succ.size()) {
                const unsigned q = blocks[b].succ[path.back().second++];
                if (!visited[q]) visited[q] = 1, path.push_back({ q, 0 });
                continue;
            }
            post.push_back(b);
            path.pop_back();
        }
        for (size_t i = 0; i < post.size(); i++) order[post[i]] = (unsigned)(post.size() - 1 - i);
        std::vector<unsigned> ways(n, 0); // 几条边进来（不算转回循环头的）
        for (unsigned b : post)
            for (unsigned q : blocks[b].succ) {
                if (dom.above(q, b)) continue;
                if (order[q] <= order[b]) missing("控制流里有好几个入口的循环");
                ways[q]++;
            }
        std::vector<unsigned> heads; // 从外往里
        for (unsigned b : post)
            if (loop_of_header[b] != NONE - 1) heads.push_back(b);
        std::sort(heads.begin(), heads.end(), [&](unsigned x, unsigned y) { return order[x] < order[y]; });
        for (unsigned y : post) {
            if (!y) continue;
            const unsigned d = dom.up[y];
            unsigned out = NONE; // 最外面那个有 d、没有 y 的循环
            for (unsigned h : heads)
                if (loop_body[h].count(d) && !loop_body[h].count(y)) {
                    out = h;
                    break;
                }
            if (out != NONE) after[out].insert({ order[y], y });
            else if (ways[y] == 1) nested[y] = 1;
            else hangs[d].insert({ order[y], y });
        }
        declare("uint", "kto");
        Queue late;
        Piece p = write_once(0, late);
        follow(p, late, late);
        if (!p.outs.empty()) missing("控制流没写完");
        settle(p.code, false);
        return p.code;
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
        if (n != m.blocks) return missing("基本块数对不上");
        for (unsigned b = 0; b < n; b++) {
            if (blocks[b].insts.empty()) return missing("空的基本块");
            const Inst &t = terminator(b);
            const bool jump = t.code == 11 && (t.extra.size() == 1 || (t.extra.size() == 2 && !t.args.empty())), pick = t.code == 12 && t.extra.size() % 2 && !t.args.empty();
            if (t.code != 10 && t.code != 15 && !jump && !pick) return missing("这种跳转（位码指令 " + std::to_string(t.code) + "）");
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
        find_copies();
        find_tables();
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
        find_rereads();
        for (const Inst &inst : m.body) wide_atomics |= inst.code == 34 && !inst.args.empty() && int_constant(inst.args[0]) == 78 && type_name(inst.type) == "long";
        find_stale();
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
        seen.assign(n, 0);
        find_waves();
        const std::string before = declarations;
        std::string code = region(0, NONE);
        if (messy) {
            declarations = before;
            code = once();
        }
        body += declarations + code;
    }

    // 输入输出结构
    std::string attribute(const Element &e, bool input, unsigned row = 0)
    {
        unsigned index = row < e.indices.size() ? e.indices[row] : (e.indices.empty() ? 0 : e.indices[0]) + row;
        bool arrays = e.system_value == 0 || e.system_value == 16 || e.system_value == 6; // 能占几行的：普通语义、渲染目标、剪裁距离
        if (e.rows > 1 && (!arrays || (s.stage == STAGE_VERTEX && input))) missing("签名里一项占几行的（这种：系统值或顶点输入）");
        switch (e.system_value) {
        case 6: // 剪裁距离：Metal 那个数组像素着色器读不到，另外抄一份当普通的传过去（探针 old_clip_groups）
            if (s.stage == STAGE_VERTEX ? input : !input) break;
            [[fallthrough]];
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
        case 4: if (!input && s.stage == STAGE_VERTEX) return "[[render_target_array_index]]"; break;
        case 5: if (!input && s.stage == STAGE_VERTEX) return "[[viewport_array_index]]"; break;
        case 10: if (!input && s.stage == STAGE_VERTEX && s.as_function) return "[[primitive_id]]"; break; // 几何着色器交给像素着色器的图元号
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
    std::string clip_field(const char *mark)
    {
        unsigned all = 0;
        for (const Element &e : s.outputs) all += clip_count(e);
        if (all > 8) missing("剪裁距离超过 8 个");
        return all ? "    float kclip" + std::string(mark) + "[" + std::to_string(all) + "];\n" : "";
    }
    // 输出里不是四个分量的：深度、覆盖掩码、渲染目标层号、视口号、图元号是一个数；剪裁距离另外放（clip_field）
    bool scalar_output(const Element &e)
    {
        return e.system_value == 4 || e.system_value == 5 || e.system_value == 10 || e.system_value == 14 || e.system_value == 17 || e.system_value == 18 || e.system_value == 19;
    }
    bool picks_place(const Element &e) { return s.stage == STAGE_VERTEX && !s.as_function && (e.system_value == 4 || e.system_value == 5); }
    // 先测深度的像素着色器自己写的深度不算数（探针 early_own_*），Metal 也不许两样一起写：这一项不要了
    bool ignored_output(const Element &e) { return s.early && e.system_value >= 17 && e.system_value <= 19; }
    // 画布要的类型和签名里写的不一样（Options::targets）：答要哪一种，一样的答空
    std::string target_type(const Element &e, unsigned row) const
    {
        if (s.stage != STAGE_PIXEL || e.system_value != 16) return "";
        const unsigned index = row < e.indices.size() ? e.indices[row] : (e.indices.empty() ? 0 : e.indices[0]) + row;
        static const char *const types[] = { "", "float", "uint", "int" };
        return index < 8 ? types[(options.targets >> (2 * index)) & 3] : "";
    }
    std::string as_target(const Element &e, unsigned row, const std::string &value) // 位原样搬过去；半精度的先变回 32 位
    {
        const std::string wanted = target_type(e, row), from = element_type(e);
        return wanted.empty() ? value : "as_type<" + wanted + ">(" + (from == "half" ? "float(" + value + ")" : value) + ")";
    }
    std::string output_field(const Element &e)
    {
        if (ignored_output(e)) return "";
        std::string a = attribute(e, false), n = field("o", e.id);
        if (scalar_output(e)) return std::string("    ") + (e.system_value >= 17 ? "float " : "uint ") + n + " " + a + ";\n";
        std::string rows;
        for (unsigned r = 0; r < std::max(e.rows, 1u); r++) {
            const std::string wanted = target_type(e, r);
            rows += "    " + (wanted.empty() ? element_type(e) : wanted) + "4 " + row_field("o", e, r) + " " + attribute(e, false, r) + ";\n";
        }
        return rows;
    }

    // 翻成普通函数（拼网格着色器用）：输入输出结构不带属性；几何着色器另写带属性的顶点、图元结构和出顶点的函数
    std::string plain_fields(const char *prefix, const Element &e)
    {
        std::string n = field(prefix, e.id);
        if (e.system_value == 6) return prefix[0] == 'o' ? "" : "    float " + n + "[" + std::to_string(clip_count(e)) + "];\n";
        if (prefix[0] == 'o' && scalar_output(e)) return std::string("    ") + (e.system_value >= 17 ? "float " : "uint ") + n + ";\n";
        std::string rows;
        for (unsigned r = 0; r < std::max(e.rows, 1u); r++) rows += "    " + element_type(e) + "4 " + row_field(prefix, e, r) + ";\n";
        return rows;
    }
    // 控制点、整块面的数在线程组之间传，装得越紧越好：几个分量就占几个
    std::string packed_fields(const char *prefix, const std::vector<Element> &list)
    {
        std::string rows;
        for (const Element &e : list)
            for (unsigned r = 0; r < std::max(e.rows, 1u); r++) rows += "    " + element_type(e) + " " + row_field(prefix, e, r) + "[" + std::to_string(std::max(e.columns, 1u)) + "];\n";
        return rows.empty() ? "    uint keainie_unused;\n" : rows;
    }
    // 交给光栅化的顶点、图元长什么样（几何、域着色器）：属性照顶点着色器的输出写。层号、视口号、图元号是一个图元一个
    std::string raster_structs(const std::string &clips)
    {
        const Stage saved = s.stage;
        s.stage = STAGE_VERTEX;
        std::string vertex, prim, to_vertex, to_prim;
        if (!clips.empty()) {
            vertex = clip_field(" [[clip_distance]] ");
            to_vertex = "    for (uint c = 0; c < sizeof(o.kclip) / sizeof(float); c++) v.kclip[c] = o.kclip[c];\n";
        }
        for (const Element &e : s.outputs) {
            bool per_prim = e.system_value == 4 || e.system_value == 5 || e.system_value == 10;
            std::string fields = output_field(e);
            (per_prim ? prim : vertex) += fields;
            std::string n = field("o", e.id);
            for (unsigned c = 0; c < clip_count(e); c++) {
                const std::string to = "    v." + row_field("o", e, c / e.columns);
                if (c % e.columns == 0) to_vertex += to + " = float4(0.0f);\n";
                to_vertex += to + "[" + std::to_string(c % e.columns) + "] = o.kclip[" + std::to_string(clip_place(s, e) + c) + "];\n";
            }
            if (e.system_value == 6) continue;
            for (unsigned r = 0; r < (scalar_output(e) ? 1u : std::max(e.rows, 1u)); r++) {
                std::string f = scalar_output(e) ? n : row_field("o", e, r);
                (per_prim ? to_prim : to_vertex) += "    " + std::string(per_prim ? "p." : "v.") + f + " = o." + f + ";\n";
            }
        }
        s.stage = saved;
        // 层号、视口号原样再带一份给像素着色器读（光栅化用的那个过了界会被夹成 0）
        for (const Element &e : s.outputs)
            if (e.system_value == 4 || e.system_value == 5) {
                const std::string own = e.system_value == 4 ? "klayer" : "kview";
                prim += "    uint " + own + " [[user(" + own + ")]];\n";
                to_prim += "    p." + own + " = o." + field("o", e.id) + ";\n";
            }
        if (options.points) vertex += "    float kpoint [[point_size]];\n", to_vertex += "    v.kpoint = 1.0f;\n";
        if (options.primitive) prim += "    uint kprimitive [[primitive_id]];\n", to_prim += "    p.kprimitive = 0u;\n";
        std::string o = "struct KeainieVertex {\n" + vertex + "};\n"
                        "static inline KeainieVertex keainie_vertex(thread const KeainieOut &o)\n{\n    KeainieVertex v;\n" + to_vertex + "    return v;\n}\n";
        if (!prim.empty())
            o += "struct KeainiePrim {\n" + prim + "};\n"
                 "static inline KeainiePrim keainie_prim(thread const KeainieOut &o)\n{\n    KeainiePrim p;\n" + to_prim + "    return p;\n}\n";
        return o;
    }
    // 外壳、域着色器：控制点在线程组共享内存、物体交给网格的数据里，不是线程自己的
    void write_patch_function(const std::string &program_scope, const std::string &list)
    {
        std::string &o = s.msl;
        o = "namespace " + s.name_space + " {\n" + program_scope;
        const std::string in = "struct KeainieIn {\n" + packed_fields("i", s.inputs) + "};\n", constants = "struct KeainieConstants {\n" + packed_fields("c", s.constants) + "};\n";
        if (s.stage == STAGE_HULL && !options.part) {
            o += in + "struct KeainieOut {\n" + packed_fields("o", s.outputs) + "};\n";
            if (!s.copies)
                o += "static inline KeainieOut keainie_main(threadgroup const KeainieIn *vin, uint point, uint primitive" + list + ")\n{\n    KeainieOut out = {};\n" + body + "    return out;\n}\n";
        } else if (s.stage == STAGE_HULL) { // 几段共用头一段的结构
            o += options.part == 1 ? "using khs::KeainieIn;\nusing khs::KeainieOut;\n" + constants : std::string("using khs::KeainieIn;\nusing khs::KeainieOut;\nusing kc1::KeainieConstants;\n");
            o += "static inline void keainie_main(threadgroup const KeainieIn *vin, threadgroup const KeainieOut *vout, uint primitive, uint gsi, thread KeainieConstants &out" + list + ")\n{\n" + body + "}\n";
        } else {
            s.structs = in + constants;
            std::string out;
            for (const Element &e : s.outputs) out += plain_fields("o", e);
            const std::string clips = clip_field("");
            o += "struct KeainieOut {\n" + out + clips + "    uint keainie_unused;\n};\n" + raster_structs(clips) +
                 "static inline KeainieOut keainie_main(const object_data KeainieIn *vin, const object_data KeainieConstants &constants, float3 at, uint primitive" + list +
                 ")\n{\n    KeainieOut out = {};\n" + body + "    return out;\n}\n";
        }
        o += "}\n";
    }
    void write_function(const std::string &program_scope, const std::vector<std::string> &resource_params, bool unsupported_params)
    {
        if (unsupported_params) missing("网格着色器里的顶点、几何、外壳、域着色器从描述符堆取资源或用超过 16 个采样器");
        if (thread_id || group_id || local_id || local_index || lane_index || lane_count || front_facing || sample_id || input_coverage || primitive_id)
            missing("顶点、几何着色器翻成函数时用到的这种系统值");
        bool geometry = s.stage == STAGE_GEOMETRY;
        std::string list;
        for (const std::string &p : resource_params) {
            s.params.push_back(p);
            list += ", " + p.substr(0, p.find(" [["));
        }
        if (s.stage == STAGE_HULL || s.stage == STAGE_DOMAIN) {
            settle_commutes();
            write_patch_function(program_scope, list);
            return;
        }
        std::string in, out;
        for (const Element &e : s.inputs) {
            if (!geometry && (e.system_value == 1 || e.system_value == 2)) continue; // 顶点号、实例号是参数
            in += plain_fields("i", e);
        }
        for (const Element &e : s.outputs) out += plain_fields("o", e);
        const std::string clips = clip_field("");
        out += clips;
        settle_commutes();
        std::string &o = s.msl;
        o = "namespace " + s.name_space + " {\n" + program_scope + "struct KeainieIn {\n" + in + "    uint keainie_unused;\n};\n" +
            "struct KeainieOut {\n" + out + "    uint keainie_unused;\n};\n";
        if (!geometry) {
            o += "static inline KeainieOut keainie_main(KeainieIn in, uint vid, uint base_vid, uint iid, uint base_iid" + list + ")\n{\n    KeainieOut out = {};\n" + body +
                 "    return out;\n}\n}\n";
            return;
        }
        if (s.gs_input != 1 && s.gs_input != 2 && s.gs_input != 3) missing("几何着色器的这种输入图元（" + std::to_string(s.gs_input) + "）");
        if (s.gs_topology != 5) missing("几何着色器出三角形条带以外的图元（" + std::to_string(s.gs_topology) + "）");
        unsigned max_vertices = std::max(1u, s.gs_max_vertices), max_prims = std::max(1u, max_vertices > 2 ? max_vertices - 2 : 1u);
        if (max_vertices > 256) missing("几何着色器一次出超过 256 个顶点");
        o += raster_structs(clips);
        std::string mv = std::to_string(max_vertices), mp = std::to_string(max_prims);
        // 出顶点：按三角形条带拆成三角形，单数个三角形换后两个顶点的次序（绕向和条带一样，领头的不变）
        o += "constant constexpr uint KEAINIE_MAX_VERTICES = " + mv + ", KEAINIE_MAX_PRIMS = " + mp + ";\n"
             "struct KeainieEmit {\n    KeainieOut v[" + mv + "];\n    uint3 t[" + mp + "];\n    uint n, p, strip;\n};\n"
             "static inline void keainie_emit(thread KeainieEmit &em, thread const KeainieOut &o)\n{\n"
             "    if (em.n >= " + mv + "u) return;\n    em.v[em.n] = o;\n"
             "    if (++em.strip >= 3u && em.p < " + mp + "u) em.t[em.p++] = (em.strip & 1u) ? uint3(em.n - 2u, em.n - 1u, em.n) : uint3(em.n - 2u, em.n, em.n - 1u);\n"
             "    em.n++;\n}\n";
        o += "static inline void keainie_main(thread const KeainieIn *vin, uint primitive, uint gsi, thread KeainieEmit &em" + list +
             ")\n{\n    KeainieOut out = {};\n" + body + "}\n}\n";
    }

    // SampleMask：程序自己不输出覆盖掩码的，加一项、开头就填好；自己输出的，每个出口再与上它
    void mask_output(std::string &fields)
    {
        const std::string mask = std::to_string(options.sample_mask) + "u";
        for (const Element &e : s.outputs)
            if (e.system_value == 14) {
                const std::string leave = "return out;", with = "{ out." + field("o", e.id) + " &= " + mask + "; return out; }";
                for (size_t at = 0; (at = body.find(leave, at)) != std::string::npos; at += with.size()) body.replace(at, leave.size(), with);
                body += "    out." + field("o", e.id) + " &= " + mask + ";\n";
                return;
            }
        fields += "    uint kmask [[sample_mask]];\n";
        body = "    out.kmask = " + mask + ";\n" + body;
    }

    // 一个采样点跑一回的：读了第几个采样点，或者有按采样点插值的输入
    bool per_sample() const
    {
        if (sample_id) return true;
        for (const Element &e : s.inputs) // 声明了就算，读没读都一样（探针 mask_each_cover）
            if (e.system_value == 12 || e.interpolation == 6 || e.interpolation == 7) return true;
        return false;
    }
    static bool flat_on_screen(const Element &e) { return e.interpolation == 4 || e.interpolation == 5 || e.interpolation == 7; }
    // 哪些句柄拿去动计数器：标过样子的（AnnotateHandle），取它的那个也算
    void find_counted()
    {
        for (const Inst &inst : m.body)
            if (inst.code == 34 && inst.args.size() > 1 && int_constant(inst.args[0]) == 70) counting.insert(inst.args[1]);
        if (counting.empty()) return;
        for (const Inst &inst : m.body)
            if (inst.code == 34 && inst.args.size() > 1 && int_constant(inst.args[0]) == 216 && counting.count(inst.value)) counting.insert(inst.args[1]);
        for (const Inst &inst : m.body) // 同一个缓冲可能取了几回句柄，动计数器的那个不一定在前面
            if (inst.code == 34 && inst.args.size() > 2 && int_constant(inst.args[0]) == 57 && counting.count(inst.value) && int_constant(inst.args[1]) == CLASS_UAV) counted.insert((unsigned)int_constant(inst.args[2]));
    }
    // 哪些输入要声明成 interpolant：EvaluateAttribute 点到的；SampleMask 不是全开时带 centroid 的
    void find_pulled()
    {
        if (s.stage != STAGE_PIXEL) return;
        const auto wanted = [&](const Element &e) {
            if (e.system_value || e.interpolation == 1) return false;
            const std::string t = element_type(e);
            return t == "float" || t == "half";
        };
        samples_ahead = per_sample();
        for (const Inst &inst : m.body) {
            if (inst.code != 34 || inst.args.empty()) continue;
            const uint64_t op = int_constant(inst.args[0]);
            samples_ahead |= op == 90;
            if (inst.args.size() < 2) continue;
            atomics_ahead |= op == 70 || op == 78 || op == 79;
            if (op == 82) drops = true;
            if (op != 87 && op != 88 && op != 89) continue;
            const Element *e = element(s.inputs, int_constant(inst.args[1]));
            if (e && wanted(*e)) pulled_inputs.insert(e->id);
        }
        if (own_middle())
            for (const Element &e : s.inputs)
                if ((e.interpolation == 3 || e.interpolation == 5) && wanted(e)) pulled_inputs.insert(e.id);
    }

    void write()
    {
        find_counted();
        find_wide_handles();
        find_shared();
        find_pulled();
        instructions();
        std::string opening;
        const bool each = per_sample(); // D3D 那边也是一个采样点跑一回
        for (const Element &e : s.inputs) {
            if (!pulled_inputs.count(e.id)) continue;
            for (unsigned r = 0; r < std::max(e.rows, 1u); r++) {
                const std::string from = "in." + row_field("i", e, r);
                std::string at = from + ".interpolate_at_center()";
                if (e.interpolation == 3 || e.interpolation == 5) at = middle(from);
                if (e.interpolation == 6 || e.interpolation == 7) at = from + ".interpolate_at_sample(sample)", sample_id = true;
                opening += "    const " + element_type(e) + "4 k" + row_field("i", e, r) + " = " + at + ";\n";
            }
        }
        if (place) opening += "    const float4 kplace = keainie_place(" + place_field + ", " + (place == 1 ? "get_sample_position(sample)" : "keainie_middle(kcover, " + sample_mask() + ")") + ");\n";
        if (puts_guarded) {
            const std::string mask = std::to_string(options.sample_mask) + "u";
            std::string put = "true";
            if (each) {
                if (options.masked) put = "((" + mask + " >> sample) & 1u) != 0u", sample_id = true;
            } else if (atomics) put = "sample == ctz(kcover)", sample_id = cover = true;
            else if (options.masked) put = "kcover != 0u", cover = true;
            opening += "    const bool kput = " + put + ";\n";
        }
        if (body.find("kgone") != std::string::npos) opening += "    bool kgone = false;\n";
        if (cover) {
            input_coverage = true;
            const std::string mask = options.masked ? " & " + std::to_string(options.sample_mask) + "u" : "";
            opening = "    const uint kcover = coverage" + mask + ";\n" + opening;
        }
        prologue = opening + prologue;
        body = prologue + (strict ? loosen(body) : body);
        program_scope = (strict ? "#pragma METAL fp math_mode(safe)\n#pragma METAL fp contract(off)\n" : "") + exact_functions() + program_scope;
        // Metal 的 [[position]] 一直是像素正中的（一个采样点跑一次也是），不收 sample、centroid 这些修饰：按斜率挪到那个采样点上（探针 many_place）。
        // 只挪横竖和深度那两样加上 w 的倒数，它们在屏幕上都是直的。centroid：每个采样点都盖住了就是正中，不然挑一个盖住的
        if (place)
            program_scope += "static inline float2 keainie_middle(uint coverage, uint mask)\n{\n    const uint seen = keainie_seen(coverage, mask);\n"
                             "    return seen == keainie_all() ? float2(0.5f) : get_sample_position(ctz(seen));\n}\n"
                             "static inline float4 keainie_place(float4 p, float2 at)\n{\n    const float2 o = at - 0.5f;\n"
                             "    return float4(p.xy + o, p.zw + dfdx(p.zw) * o.x + dfdy(p.zw) * o.y);\n}\n";
        if (place || (own_middle() && !pulled_inputs.empty()))
            program_scope = "static inline uint keainie_all() { return (1u << get_num_samples()) - 1u; }\n"
                            "static inline uint keainie_seen(uint coverage, uint mask)\n{\n    const uint seen = coverage & keainie_all();\n    return seen ? seen : mask & keainie_all();\n}\n" + program_scope;
        if (turns)
            program_scope += "static inline ushort keainie_first(bool turn)\n{\n    const ulong mine = ulong(simd_ballot(turn)), any = ulong(simd_ballot(true));\n    return ushort(ctz(mine ? mine : any));\n}\n";
        if (wide_waves) {
            for (const char *const one : { "sum", "before" }) { // 低 32 位再拆两半加，进位才不丢（一个波最多 64 条道）
                const std::string fn = *one == 's' ? "simd_sum(" : "simd_prefix_exclusive_sum(";
                program_scope += "static inline long keainie_wave_" + std::string(one) + "(long x)\n{\n    const uint2 v = as_type<uint2>(x);\n    return long(ulong(" + fn + "v.x & 0xffffu)) + (ulong(" + fn +
                                 "v.x >> 16)) << 16) + (ulong(" + fn + "v.y)) << 32));\n}\n";
            }
            for (const char *const one : { "min", "max" }) { // 先比高的一半，高的一样的再比低的
                const std::string fn = "simd_" + std::string(one) + "(";
                program_scope += "static inline long keainie_wave_" + std::string(one) + "(long x, uint flip)\n{\n    const uint2 v = as_type<uint2>(x) ^ uint2(0u, flip);\n    const uint high = " + fn + "v.y);\n    return as_type<long>(uint2(" +
                                 fn + "v.y == high ? v.x : " + (one[1] == 'i' ? "~0u" : "0u") + "), high ^ flip));\n}\n";
            }
            program_scope += "static inline long keainie_wave_product(bool before, long x)\n{\n    const ulong on = ulong(simd_ballot(true));\n    const uint2 v = as_type<uint2>(x);\n    const uint mine = simd_prefix_exclusive_sum(1u);\n"
                             "    ulong product = 1ul;\n    uint nth = 0u;\n    for (ushort i = 0; i < 64; i++) {\n        if (!(on >> i & 1ul)) continue;\n        const ulong one = as_type<ulong>(simd_shuffle(v, i));\n"
                             "        if (!before || nth < mine) product *= one;\n        nth++;\n    }\n    return long(product);\n}\n";
        }
        if (sad)
            program_scope += "static inline uint keainie_msad(uint a, uint b, uint sum)\n{\n    const uint4 r = uint4(as_type<uchar4>(a)), x = uint4(as_type<uchar4>(b));\n"
                             "    const uint4 d = select(absdiff(r, x), uint4(0), r == 0u);\n    return sum + d.x + d.y + d.z + d.w;\n}\n";
        if (sample_places)
            program_scope += "constant char2 keainie_places[16] = { {0, 0}, {0, 0}, {4, 4}, {-4, -4}, {-2, -6}, {6, -2}, {-6, 2}, {2, 6},\n"
                             "    {1, -3}, {-1, 3}, {5, 1}, {-3, -5}, {-5, 5}, {-7, -1}, {3, 7}, {7, -7} };\n" // 1、2、4、8 倍的各从第 1、2、4、8 个起
                             "static inline float2 keainie_sample_place(uint samples, uint i)\n{\n"
                             "    return i < samples && samples <= 8u ? float2(keainie_places[samples + i]) / 16.0f : float2(0.0f);\n}\n";
        if (half_bits)
            program_scope += "static inline int keainie_half_bits(float v)\n{\n    half h = half(v);\n"
                             "    bool grew = (as_type<uint>(float(h)) & 0x7fffffffu) > (as_type<uint>(v) & 0x7fffffffu) && (as_type<uint>(v) & 0x7fffffffu) < 0x7f800000u;\n"
                             "    return int(as_type<ushort>(h)) - (grew ? 1 : 0);\n}\n";
        if (half_values)
            program_scope += "static inline float keainie_half_value(half h)\n{\n#pragma METAL fp math_mode(safe)\n    uint b = as_type<ushort>(h);\n"
                             "    return (b & 0x7c00u) == 0x7c00u ? as_type<float>(((b & 0x8000u) << 16) | 0x7f800000u | ((b & 0x3ffu) << 13)) : float(h);\n}\n";
        // 64 位原子的纹理当 ulong 看：读出来拆成 (低 32 位, 高 32 位, 0, 1)（D3D 的 R32G32_UINT），写的时候拼回去
        if (!wide.empty() || !wide_cells.empty())
            program_scope += "static inline uint4 keainie_wide_read(ulong4 v) { return uint4(uint(v.x), uint(v.x >> 32), 0u, 1u); }\n"
                             "static inline ulong4 keainie_wide_write(uint4 v) { return ulong4(ulong(v.x) | (ulong(v.y) << 32)); }\n";
        // 64 位的一次读完；volatile 的不会被挪到循环外面。原子做过的格子一定按 8 字节对齐，没对齐的不会有别人同时在改
        if (loads_wide)
            program_scope += "static inline uint2 keainie_load64(const device uint *p)\n{\n"
                             "    if ((ulong(p) & 7ul) == 0ul) return as_type<uint2>(*(const volatile device ulong *)p);\n"
                             "    return uint2(atomic_load_explicit((const device atomic_uint *)p, memory_order_relaxed), atomic_load_explicit((const device atomic_uint *)(p + 1), memory_order_relaxed));\n}\n";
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
        // 一整排的不绑：没按算出来的下标挑过的（常量下标的各自添过了，或者根本没用）就不留
        s.resources.erase(std::remove_if(s.resources.begin(), s.resources.end(), [](const Resource &r) { return !r.single() && !r.picked; }), s.resources.end());
        place_heap_views();
        std::string &o = s.msl;
        o = "#include <metal_stdlib>\nusing namespace metal;\n\n" + program_scope + (program_scope.empty() ? "" : "\n");
        std::vector<std::string> parameters;
        if (s.as_function && (s.stage == STAGE_PIXEL || s.stage == STAGE_COMPUTE)) {
            missing("这种着色器翻成函数（" + std::to_string(s.stage) + "）");
            return;
        }
        if (!s.as_function && (s.stage == STAGE_VERTEX || s.stage == STAGE_PIXEL)) {
            std::string fields;
            for (const Element &e : s.inputs) {
                if (s.stage == STAGE_VERTEX && (e.system_value == 1 || e.system_value == 2)) continue; // 顶点号、实例号是函数参数
                if (s.stage == STAGE_PIXEL && parameter_input(e)) continue;
                if (s.stage == STAGE_PIXEL && e.system_value == 7) continue; // 剔除距离：还没做，读了算缺
                for (unsigned r = 0; r < std::max(e.rows, 1u); r++) {
                    std::string type = element_type(e) + "4", mark = attribute(e, true, r);
                    if (pulled_inputs.count(e.id)) // interpolant 自己说怎么插，不要后面那个修饰
                        type = "interpolant<" + type + ", interpolation::" + (flat_on_screen(e) ? "no_perspective" : "perspective") + ">", mark = mark.substr(0, mark.find("]]") + 2);
                    fields += "    " + type + " " + row_field("i", e, r) + " " + mark + ";\n";
                }
            }
            if (s.stage == STAGE_PIXEL && target_layer && s.layer_from) {
                fields += std::string("    uint klayer [[user(klayer)") + (s.layer_from == 2 ? ", flat]];\n" : "]];\n");
                body = "    uint layer = in.klayer;\n" + body;
            }
            if (s.stage == STAGE_PIXEL && viewport_index && s.view_from) {
                fields += std::string("    uint kview [[user(kview)") + (s.view_from == 2 ? ", flat]];\n" : "]];\n");
                body = "    uint viewport = in.kview;\n" + body;
            }
            if (!fields.empty()) {
                o += "struct KeainieIn {\n" + fields + "};\n";
                parameters.push_back("KeainieIn in [[stage_in]]");
            }
            o += "struct KeainieOut {\n";
            for (const Element &e : s.outputs) {
                o += output_field(e);
                if (picks_place(e)) o += e.system_value == 4 ? "    uint klayer [[user(klayer)]];\n" : "    uint kview [[user(kview)]];\n";
                if (picks_place(e) && e.system_value == 4) parameters.push_back("constant uint &klayers [[buffer(" + std::to_string(LAYERS_SLOT) + ")]]");
            }
            o += clip_field(" [[clip_distance]] ");
            if (s.stage == STAGE_PIXEL && options.masked) mask_output(o);
            o += "};\n\n";
        } else if (!s.as_function && s.stage != STAGE_COMPUTE) {
            missing("这种着色器（" + std::to_string(s.stage) + "）");
            return;
        }
        // 直接绑不下的放进参数缓冲 kmore：第 16 个起的采样器占前面几项（按采样器号），第 9 张起的可读写纹理接在后面
        unsigned more = 0, read_write = 0;
        std::vector<std::string> more_fields;
        std::string more_locals;
        for (Resource &r : s.resources)
            if (r.single() && r.cls == CLASS_SAMPLER && r.slot >= DIRECT_SAMPLERS) more = std::max(more, r.slot - DIRECT_SAMPLERS + 1);
        more_fields.assign(more, "sampler");
        for (Resource &r : s.resources) {
            r.more = -1;
            if (!r.single()) continue; // 按下标从表里挑的一整排
            if (r.buffer && r.slot >= HEAP_SLOT_END) missing("缓冲槽不够（" + std::to_string(r.slot + 1) + " 个缓冲）");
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
        }
        if (s.facts) parameters.push_back("constant uint *kfacts [[buffer(" + std::to_string(FACTS_SLOT) + ")]]");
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
        if (target_layer && !s.layer_from) parameters.push_back("uint layer [[render_target_array_index]]");
        if (viewport_index && !s.view_from) parameters.push_back("uint viewport [[viewport_array_index]]");
        // D3D 读到的覆盖是测深度之前的，提前测的也是（探针 mask_half_shown_early）。提前测、又要挑头一个采样点做原子操作的，
        // 得知道哪几个过了测试（没过的不跑），Metal 一个函数里只给要一种：只好都用测完的
        const bool tested = s.early && atomics && !each;
        if (tested && (cover_asked || (own_middle() && !pulled_inputs.empty()))) {
            static std::atomic<bool> told;
            if (!told.exchange(true)) fprintf(stderr, "keainie-d3d12: 没做 提前测深度、有原子操作的像素着色器里读 SV_Coverage（读到的是测完深度剩下的）\n");
        }
        if (input_coverage) parameters.push_back(std::string("uint coverage [[sample_mask") + (tested ? ", post_depth_coverage]]" : "]]"));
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
        // SampleMask 不是全开的：Metal 提前测的时候还不知道要盖掉哪些采样点，深度会多写。先测后测看不出来的改成后测：没有写、没有丢弃，
        // 也不自己给掩码、不拿透明度换掩码（D3D 先写的深度，后来的掩码收不回：探针 mask_early_out、mask_early_faint）
        const bool own_mask = std::any_of(s.outputs.begin(), s.outputs.end(), [](const Element &e) { return e.system_value == 14; });
        if (s.early && options.masked && !s.writes && !drops && !own_mask && !options.alpha_mask) s.early = false;
        if (s.early && options.masked) {
            static std::atomic<bool> told;
            if (!told.exchange(true))
                fprintf(stderr, "keainie-d3d12: 没做 提前测深度的像素着色器里有写缓冲、丢弃或自己给的掩码，管线的 SampleMask 又不是全开（盖掉的采样点上深度会多写）\n");
        }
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
#include "shex.h"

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

// 走网格那条路的着色器都要的开头：画的参数、自己读索引
std::string mesh_opening()
{
    return "#include <metal_stdlib>\nusing namespace metal;\n\n"
           "static inline uint kw(const device uchar *b, uint at) { return uint(b[at]) | (uint(b[at + 1]) << 8) | (uint(b[at + 2]) << 16) | (uint(b[at + 3]) << 24); }\n"
           "static inline uint kh(const device uchar *b) { return uint(b[0]) | (uint(b[1]) << 8); }\n"
           "struct KeainieDraw {\n    uint prims, instances, first_instance, indexed;\n    uint first, index32, strip, layers;\n    int base_vertex;\n"
           "    uint index_offset;\n    uint index_size, viewports;\n    uint count, cut;\n    uint strides[" + std::to_string(MESH_VERTEX_SLOTS) + "], offsets[" + std::to_string(MESH_VERTEX_SLOTS) +
           "];\n    uint sizes[" + std::to_string(MESH_VERTEX_SLOTS) + "];\n    uint blocks, spare;\n    const device uint2 *cuts;\n};\n"
           "constant constexpr uint KBLOCK = " + std::to_string(CUT_BLOCK) + "u;\n"
           "static inline uint kindex(constant KeainieDraw &kd, const device uchar *kib, uint i) // 过了索引缓冲视图的界：索引当 0\n{\n"
           "    return i >= kd.index_size / (kd.index32 ? 4u : 2u) ? 0u : kd.index32 ? kw(kib, kd.index_offset + i * 4u) : kh(kib + kd.index_offset + i * 2u);\n}\n"
           // 有断开值的：图元号只数凑成了的，绕向从每一段的头上重新算（探针 cut_*_gs）。有表的从那一块起数，没有的从头数；没有这个图元答 false
           "static inline bool kfind(constant KeainieDraw &kd, const device uchar *kib, uint n, uint prim, thread uint &start, thread bool &odd)\n{\n"
           "    uint run = 0u, whole = 0u, at = 0u;\n"
           "    if (kd.blocks) {\n"
           "        if (!kd.cuts[0].y) return true; // 一个断开的都没有\n"
           "        if (prim >= kd.cuts[0].x) return false;\n"
           "        uint low = 0u, high = kd.blocks;\n"
           "        while (high - low > 1u) {\n            const uint middle = (low + high) / 2u;\n            if (kd.cuts[middle + 1u].y <= prim) low = middle;\n            else high = middle;\n        }\n"
           "        run = kd.cuts[low + 1u].x, whole = kd.cuts[low + 1u].y, at = low * KBLOCK;\n"
           "    }\n"
           "    for (; at < kd.count; at++) {\n"
           "        if (kindex(kd, kib, kd.first + at) == kd.cut) run = 0u;\n"
           "        else if (run++, (kd.strip ? run >= n : run % n == 0u) && whole++ == prim) break;\n"
           "    }\n"
           "    start = at + 1u - n;\n    odd = kd.strip && ((run - n) & 1u);\n    return at < kd.count;\n}\n\n";
}
// 几个着色器拼在一个入口里：一样的参数（kfacts、绑在同一个槽上的同一个资源）共用，同名不同槽的后来的改名。args 是调用每个时填的
void join_params(const std::vector<const Shader *> &shaders, const std::vector<std::string> &prefixes, std::vector<std::string> &params, std::vector<std::string> &args)
{
    std::set<std::string> names;
    for (size_t k = 0; k < shaders.size(); k++) {
        args.emplace_back();
        for (const std::string &p : shaders[k]->params) {
            std::string name = param_name(p);
            if (std::find(params.begin(), params.end(), p) != params.end()) {
                args.back() += ", " + name;
                continue;
            }
            const size_t at = p.substr(0, p.find(" [[")).rfind(name);
            std::string given = name, whole = p;
            while (std::find(params.begin(), params.end(), whole) == params.end() && names.count(given))
                given = prefixes[k] + given, whole = p.substr(0, at) + given + p.substr(at + name.size());
            if (names.insert(given).second) params.push_back(whole);
            args.back() += ", " + given;
        }
    }
}
// 照输入布局从顶点缓冲读一个顶点，填进 in（kvs::KeainieIn）；slots 是用到哪几个缓冲
std::string read_vertex(const Shader &vs, const std::vector<MeshInput> &inputs, std::set<unsigned> &slots, std::vector<std::string> &missing)
{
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
        // 过了视图的界答 0（D3D 的输入装配：越界读到 0）。用 64 位算：顶点号是 -1 的，32 位会绕回来，去读 4 GB 以外
        fetch += "        {\n            const ulong at = ulong(" + which + ") * kd.strides[" + s + "] + " + std::to_string(in->offset) + "u;\n"
                 "            const device uchar *p = kvb" + s + " + kd.offsets[" + s + "] + at;\n"
                 "            if (at + " + std::to_string(bytes) + "u <= kd.sizes[" + s + "]) in." + fieldname("i", e, 0) + " = " +
                 (kind == kind_of(e) ? expr : type + "(" + expr + ")") + ";\n        }\n";
    }
    return fetch;
}
// 前一个着色器的输出 → 后一个的输入：系统值按种类，别的按语义名字和编号对上；答是前一个的第几项第几行，没有的答空
// clips：剪裁、剔除距离也照编号一组一组对（不要的话答头一组，几何着色器那条路自己再找）
const Element *source_of(const std::vector<Element> &from, const Element &to, unsigned row, unsigned &match_row, bool clips = false)
{
    const bool numbered = to.system_value == 25 || to.system_value == 26 || (clips && (to.system_value == 6 || to.system_value == 7));
    for (const Element &v : from)
        for (unsigned r = 0; r < std::max(v.rows, 1u); r++)
            if (to.system_value ? v.system_value == to.system_value && (!numbered || semantic_index(v, r) == semantic_index(to, row))
                                : v.system_value == 0 && same_name(v.semantic, to.semantic) && semantic_index(v, r) == semantic_index(to, row)) {
                match_row = r;
                return &v;
            }
    return nullptr;
}
std::string converted(const std::string &value, const std::string &from, const std::string &to) // 32 位的照位转
{
    if (from == to) return value;
    const bool same_size = from.compare(0, 4, "half") && from.compare(0, 4, "bool") && to.compare(0, 4, "half") && to.compare(0, 4, "bool");
    return (same_size ? "as_type<" + to + ">(" : to + "(") + value + ")";
}

} // namespace

void cut_entries(std::string &object, std::string &mesh)
{
    const std::string nothing = "struct KeainieNothing {\n    uint4 none;\n};\n";
    object = mesh_opening() + nothing +
             "[[object]] void keainie_main(object_data KeainieNothing &none [[payload]], mesh_grid_properties grid, uint tg [[threadgroup_position_in_grid]],\n"
             "    device uint4 *rough [[buffer(" + std::to_string(CUT_TABLE_SLOT) + ")]], constant uint4 &pass [[buffer(" + std::to_string(CUT_PASS_SLOT) + ")]],\n"
             "    constant KeainieDraw &kd [[buffer(" + std::to_string(MESH_DRAW_SLOT) + ")]], const device uchar *kib [[buffer(" + std::to_string(MESH_INDEX_SLOT) + ")]])\n{\n"
             "    grid.set_threadgroups_per_grid(uint3(0u));\n    const uint n = pass.y;\n"
             "    if (pass.x == 0u) { // 这一块：头一个断开在哪、有没有、那以后凑成几个、末尾连着几个\n"
             "        const uint from = tg * KBLOCK, till = min(from + KBLOCK, kd.count);\n        uint4 seen = uint4(till - from, 0u, 0u, 0u);\n"
             "        for (uint at = from; at < till; at++) {\n"
             "            if (kindex(kd, kib, kd.first + at) == kd.cut) {\n                if (!seen.y) seen.xy = uint2(at - from, 1u);\n                seen.w = 0u;\n"
             "            } else if (seen.y) {\n                seen.w++;\n                if (kd.strip ? seen.w >= n : seen.w % n == 0u) seen.z++;\n            }\n        }\n"
             "        rough[tg] = seen;\n        return;\n    }\n"
             "    device uint2 *cuts = (device uint2 *)(rough + kd.blocks);\n    uint run = 0u, whole = 0u, any = 0u;\n"
             "    for (uint k = 0u; k < kd.blocks; k++) {\n        const uint4 seen = rough[k];\n        cuts[k + 1u] = uint2(run, whole); // 进来时连着几个、前面一共几个\n"
             "        const uint after = run + seen.x;\n        whole += kd.strip ? max(after, n - 1u) - max(run, n - 1u) : after / n - run / n;\n"
             "        run = seen.y ? seen.w : after, whole += seen.z, any |= seen.y;\n    }\n    cuts[0] = uint2(whole, any);\n}\n";
    mesh = "#include <metal_stdlib>\nusing namespace metal;\nstruct KeainieSpot {\n    float4 at [[position]];\n};\n"
           "[[mesh]] void keainie_main(metal::mesh<KeainieSpot, void, 3, 1, topology::triangle> m)\n{\n    m.set_primitive_count(0u);\n}\n";
}

std::string mesh_entry(const Shader &vs, const Shader &gs, const std::vector<MeshInput> &inputs, std::vector<std::string> &missing)
{
    unsigned n = gs.gs_input == 1 ? 1 : gs.gs_input == 2 ? 2 : 3;
    std::string o = mesh_opening() + vs.msl + "\n" + gs.msl + "\n";
    std::vector<std::string> params, args;
    join_params({ &vs, &gs }, { "v_", "g_" }, params, args);
    for (const Shader *sh : { &vs, &gs })
        for (const Resource &r : sh->resources)
            if (r.buffer && r.slot >= MESH_VERTEX_SLOT) missing.push_back("网格着色器里的顶点、几何着色器一共用超过 16 个缓冲");
    std::set<unsigned> slots; // 输入布局用到的顶点缓冲
    const std::string fetch = read_vertex(vs, inputs, slots, missing);
    // 顶点着色器的输出 → 几何着色器的输入：系统值按种类，别的按语义名字和编号对上
    std::string link;
    for (const Element &g : gs.inputs) {
        for (unsigned row = 0; row < std::max(g.rows, 1u); row++) {
            unsigned match_row = 0;
            const Element *match = source_of(vs.outputs, g, row, match_row);
            if (!match) continue; // 顶点着色器没给的：留 0
            if (match->system_value == 6) { // 几组的一行一行按编号对（两边分组可以不一样：一边两项各一行，一边一项两行），一行里按分量对
                for (const Element &v : vs.outputs)
                    for (unsigned r = 0; v.system_value == 6 && r < std::max(v.rows, 1u); r++)
                        for (unsigned c = 0; semantic_index(v, r) == semantic_index(g, row) && c < std::min(v.columns, g.columns); c++)
                            link += "        vin[k]." + fieldname("i", g, 0) + "[" + std::to_string(row * g.columns + c) + "] = o.kclip[" +
                                    std::to_string(clip_place(vs, v) + r * v.columns + c) + "];\n";
                continue;
            }
            bool scalar = match->system_value == 4 || match->system_value == 5;
            std::string src = "o." + (scalar ? std::string("o") + std::to_string(match->id) : fieldname("o", *match, match_row));
            std::string value = scalar ? kind_of(g) + "4(" + src + ")" : converted(src, kind_of(*match) + "4", kind_of(g) + "4");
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
    std::string ns = std::to_string(n), gi = std::to_string(gs.gs_instances);
    o += ")\n{\n    uint gsi = tg % " + gi + "u, rest = tg / " + gi + "u;\n    uint prim = rest % kd.prims, inst = rest / kd.prims;\n"
         "    uint start = kd.strip ? prim : prim * " + ns + "u; // 这个图元从第几个索引起\n"
         "    bool odd = kd.strip && (prim & 1u);\n"
         "    if (kd.cut && !kfind(kd, kib, " + ns + "u, prim, start, odd)) {\n        m.set_primitive_count(0u);\n        return;\n    }\n"
         "    kgs::KeainieIn vin[" + ns + "] = {};\n"
         "    for (uint k = 0; k < " + ns + "u; k++) {\n"
         "        uint seq = start + k;\n";
    if (n == 3) o += "        if (odd && k > 0u) seq = start + 3u - k; // 条带里单数个三角形：后两个顶点换过来，绕向和别的一样（探针 old_strip_in）\n";
    o += "        uint vid = kd.first + seq;\n"
         "        if (kd.indexed) vid = uint(int(kindex(kd, kib, vid)) + kd.base_vertex);\n"
         "        kvs::KeainieIn in = {};\n" + fetch +
         "        kvs::KeainieOut o = kvs::keainie_main(in, vid, kd.indexed ? uint(kd.base_vertex) : kd.first, kd.first_instance + inst, kd.first_instance" + args[0] + ");\n" + link +
         "    }\n"
         "    kgs::KeainieEmit em;\n    em.n = 0;\n    em.p = 0;\n    em.strip = 0;\n"
         "    kgs::keainie_main(vin, prim, gsi, em" + args[1] + ");\n"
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

static unsigned packed_bytes(const std::vector<Element> &list) // packed_fields 写出来的结构最多几个字节
{
    unsigned bytes = 0;
    for (const Element &e : list) bytes += std::max(e.rows, 1u) * std::max(e.columns, 1u) * 4;
    return std::max(bytes, 4u);
}
PatchEntry patch_entry(const Shader &vs, const std::vector<Shader> &hull, const Shader &ds, const std::vector<MeshInput> &inputs, std::vector<std::string> &missing)
{
    PatchEntry made;
    // 两个着色器说的要对得上，对不上的真 Windows 不给管线（探针 tess_rule_*）：域、控制点的个数，域着色器要的外壳着色器都得有
    const auto has = [](const std::vector<Element> &from, const std::vector<Element> &wanted) {
        return std::all_of(wanted.begin(), wanted.end(), [&](const Element &e) {
            unsigned r = 0;
            for (unsigned row = 0; row < std::max(e.rows, 1u); row++)
                if (!source_of(from, e, row, r, true)) return false;
            return true;
        });
    };
    made.fits = hull.size() > 1 && hull[0].stage == STAGE_HULL && ds.stage == STAGE_DOMAIN && hull[0].domain == ds.domain && hull[0].points_out == ds.points_in &&
                has(hull[0].outputs, ds.inputs) && has(hull[1].constants, ds.constants);
    if (!made.fits) return made;
    const Shader &hs = hull[0], &whole = hull[1]; // 头一段是一个控制点的，后面的给整块面算数，共用一份签名
    const unsigned in = std::max(hs.points_in, 1u), out = std::max(hs.points_out, 1u);
    if (hs.points_in > 32 || hs.points_out > 32 || hs.domain < 1 || hs.domain > 3 || hs.way < 1 || hs.way > 4 || hs.shape < 1 || hs.shape > 4 ||
        (hs.shape == 2) != (hs.domain == 1 && hs.shape != 1)) {
        missing.push_back("外壳着色器的域、切法、铺成什么对不上（" + std::to_string(hs.domain) + "、" + std::to_string(hs.way) + "、" + std::to_string(hs.shape) + "）");
        return made;
    }
    for (const Shader &h : hull)
        if (h.points_in != hs.points_in || h.points_out != hs.points_out) { // 老字节码每一段各读一遍；数组照头一段开的
            missing.push_back("外壳着色器几段说的控制点个数不一样");
            return made;
        }
    const std::string points = std::to_string(in), kept = std::to_string(out);
    // 物体交给网格的：域着色器收的控制点、整块面的数、每条边怎么切（KTess 六条、每条五个 ushort）、第几块。Metal 的上限是 16 KB
    // 凑成 16 的倍数：不是的话 Metal 不报错，几块面的数写到同一处去，画着画着就少几块（M2 Max 上 92、356 字节会，136 不会）
    made.payload = (out * packed_bytes(ds.inputs) + packed_bytes(ds.constants) + 60 + 4 + 15) / 16 * 16;
    if (made.payload > 16384) missing.push_back("一块面交给域着色器的数太多（" + std::to_string(made.payload) + " 字节，Metal 最多 16384）");
    if (in * packed_bytes(hs.inputs) + out * packed_bytes(hs.outputs) > 32768 - 256) missing.push_back("外壳着色器的控制点太大（线程组共享内存最多 32 KB）");
    made.object_threads = std::max(in, out), made.mesh_threads = 32;
    const std::string shared = "constant constexpr uint KDOMAIN = " + std::to_string(hs.domain + 1) + "u, KWAY = " + std::to_string(hs.way) + "u;\n" + TESSELLATOR +
                               "namespace kds {\n" + ds.structs + "}\nstruct KeainiePatch {\n    kds::KeainieIn points[" + kept + "];\n    kds::KeainieConstants constants;\n    KTess tess;\n    uint primitive;\n};\n";

    // ---- 物体 ----
    std::vector<const Shader *> parts = { &vs };
    std::vector<std::string> prefixes = { "v_" }, params, args;
    for (const Shader &h : hull) parts.push_back(&h), prefixes.push_back("khs_"); // 几段用的是同一套资源，改名也要改成一样的
    join_params(parts, prefixes, params, args);
    for (const Shader *sh : parts)
        for (const Resource &r : sh->resources)
            if (r.buffer && r.slot >= MESH_VERTEX_SLOT) missing.push_back("顶点、外壳着色器一共用超过 16 个缓冲");
    std::set<unsigned> slots;
    const std::string fetch = read_vertex(vs, inputs, slots, missing);
    // 前一个的输出（vertex：顶点着色器的，每行四个分量、剪裁距离在一起；不然是 packed_fields 那样的）一个分量一个分量抄给后一个
    const auto wire = [&](const std::vector<Element> &from, bool vertex, const char *prefix, const std::string &source, const std::vector<Element> &to, const char *into, const std::string &target) {
        std::string text;
        for (const Element &e : to)
            for (unsigned row = 0; row < std::max(e.rows, 1u); row++) {
                unsigned r = 0;
                const Element *match = source_of(from, e, row, r, true);
                for (unsigned c = 0; c < std::max(e.columns, 1u); c++) {
                    std::string value = "0";
                    if (match && c < match->columns) {
                        const bool scalar = vertex && (match->system_value == 4 || match->system_value == 5);
                        value = vertex && match->system_value == 6 ? source + "kclip[" + std::to_string(clip_place(vs, *match) + r * match->columns + c) + "]"
                                : scalar ? source + prefix + std::to_string(match->id)
                                         : source + fieldname(prefix, *match, r) + "[" + std::to_string(c) + "]";
                        value = converted(value, scalar ? "uint" : kind_of(*match), kind_of(e));
                    }
                    text += "        " + target + fieldname(into, e, row) + "[" + std::to_string(c) + "] = " + value + ";\n";
                }
            }
        return text;
    };
    std::string &o = made.object;
    o = mesh_opening() + shared + vs.msl + "\n";
    for (const Shader &h : hull) o += h.msl + "\n";
    o += "[[object, max_total_threadgroups_per_mesh_grid(64)]] void keainie_main(object_data KeainiePatch &patch [[payload]], mesh_grid_properties grid,\n"
         "    uint tg [[threadgroup_position_in_grid]], uint t [[thread_index_in_threadgroup]],\n    constant KeainieDraw &kd [[buffer(" + std::to_string(MESH_DRAW_SLOT) +
         ")]],\n    const device uchar *kib [[buffer(" + std::to_string(MESH_INDEX_SLOT) + ")]]";
    for (unsigned s : slots) o += ",\n    const device uchar *kvb" + std::to_string(s) + " [[buffer(" + std::to_string(MESH_VERTEX_SLOT + s) + ")]]";
    for (const std::string &p : params) o += ",\n    " + p;
    o += ")\n{\n    threadgroup khs::KeainieIn kin[" + points + "];\n    threadgroup khs::KeainieOut kout[" + kept + "];\n"
         "    const uint prim = tg % kd.prims, inst = tg / kd.prims;\n    uint start = prim * " + points + "u;\n" +
         "    threadgroup uint kstart;\n    if (kd.cut) { // 一条线程找，别的等它\n        bool odd = false;\n"
         "        if (t == 0u) kstart = kfind(kd, kib, " + points + "u, prim, start, odd) ? start : ~0u;\n"
         "        threadgroup_barrier(mem_flags::mem_threadgroup);\n"
         "        if (kstart == ~0u) {\n            if (t == 0u) grid.set_threadgroups_per_grid(uint3(0u));\n            return;\n        }\n        start = kstart;\n    }\n"
         "    if (t < " + points + "u) {\n        uint vid = kd.first + start + t;\n"
         "        if (kd.indexed) vid = uint(int(kindex(kd, kib, vid)) + kd.base_vertex);\n"
         "        kvs::KeainieIn in = {};\n" + fetch +
         "        const kvs::KeainieOut o = kvs::keainie_main(in, vid, kd.indexed ? uint(kd.base_vertex) : kd.first, kd.first_instance + inst, kd.first_instance" + args[0] + ");\n" +
         wire(vs.outputs, true, "o", "o.", hs.inputs, "i", "kin[t].") +
         "    }\n    threadgroup_barrier(mem_flags::mem_threadgroup);\n";
    o += "    if (t < " + kept + "u) {\n";
    if (hs.copies) o += "        khs::KeainieOut o = {};\n" + (in == out ? wire(hs.inputs, false, "i", "kin[t].", hs.outputs, "o", "o.") : std::string());
    else o += "        const khs::KeainieOut o = khs::keainie_main(kin, t, prim" + args[1] + ");\n";
    o += "        kout[t] = o;\n" + wire(hs.outputs, false, "o", "o.", ds.inputs, "i", "patch.points[t].") +
         "    }\n    threadgroup_barrier(mem_flags::mem_threadgroup);\n    if (t) return;\n    kc1::KeainieConstants c = {};\n";
    for (size_t k = 1; k < hull.size(); k++) {
        const std::string call = hull[k].name_space + "::keainie_main(kin, kout, prim, round, c" + args[k + 1] + ");\n";
        o += "    for (uint round = 0; round < " + std::to_string(std::max(hull[k].times, 1u)) + "u; round++) " + call;
    }
    o += "    {\n" + wire(whole.constants, false, "c", "c.", ds.constants, "c", "patch.constants.") + "    }\n    patch.primitive = prim;\n    float edge[4] = {}, inside[2] = {};\n";
    for (const Element &e : whole.constants)
        for (unsigned r = 0; r < std::max(e.rows, 1u); r++) {
            const unsigned at = semantic_index(e, r);
            if (e.system_value == 25 && at < 4) o += "    edge[" + std::to_string(at) + "] = c." + fieldname("c", e, r) + "[0];\n";
            if (e.system_value == 26 && at < 2) o += "    inside[" + std::to_string(at) + "] = c." + fieldname("c", e, r) + "[0];\n";
        }
    const std::string groups = hs.shape == 1 ? "(kpoints(tess) + KPOINTS - 1u) / KPOINTS" : hs.shape == 2 ? "(tess.in[0].n + klines(tess) - 1u) / klines(tess)" : "kgroups(tess)";
    o += "    KTess tess;\n    if (!ktess(edge, inside, tess)) {\n        grid.set_threadgroups_per_grid(uint3(0u));\n        return;\n    }\n"
         "    patch.tess = tess;\n    grid.set_threadgroups_per_grid(uint3(" + groups + ", 1u, 1u));\n}\n";

    // ---- 网格 ----
    params.clear(), args.clear();
    join_params({ &ds }, { "d_" }, params, args);
    for (const Resource &r : ds.resources)
        if (r.buffer && r.slot >= MESH_VERTEX_SLOT) missing.push_back("域着色器用超过 16 个缓冲");
    const bool prim = ds.msl.find("struct KeainiePrim {") != std::string::npos;
    std::string limits; // 层号、视口号过了界当 0（Metal 不管：写到没有的层会把 GPU 卡死）
    bool lead = false;  // 有没有跟着领头的点走的
    for (const Element &e : ds.outputs) {
        if (e.system_value != 4 && e.system_value != 5) continue;
        const std::string f = "kp." + fieldname("o", e, 0), limit = e.system_value == 4 ? "kd.layers" : "kd.viewports";
        limits += "        " + f + " = uint(" + f + ") < " + limit + " ? " + f + " : 0u;\n", lead = true;
    }
    if (ds.msl.find("uint kprimitive [[primitive_id]]") != std::string::npos) limits += "        kp.kprimitive = patch.primitive;\n";
    const unsigned corners = std::min(hs.shape, 3u);
    std::string &m = made.mesh;
    m = mesh_opening() + shared + ds.msl + "\n[[mesh]] void keainie_main(metal::mesh<kds::KeainieVertex, " + std::string(prim ? "kds::KeainiePrim" : "void") + ", 256, " +
        (corners == 3 ? "512, metal::topology::triangle" : corners == 2 ? "256, metal::topology::line" : "256, metal::topology::point") + "> m,\n"
        "    const object_data KeainiePatch &patch [[payload]], uint tg [[threadgroup_position_in_grid]], uint t [[thread_index_in_threadgroup]],\n    constant KeainieDraw &kd [[buffer(" +
        std::to_string(MESH_DRAW_SLOT) + ")]]";
    for (const std::string &p : params) m += ",\n    " + p;
    m += ")\n{\n    const KTess tess = patch.tess;\n";
    if (corners == 3) m += "    const KChunk c = kchunk(tess, tg);\n    const uint points = c.points, prims = c.triangles;\n";
    else if (corners == 2) m += "    const uint own = tess.edge[0].n, from = tg * klines(tess), lines = min(klines(tess), tess.in[0].n - from), points = lines * (own + 1u), prims = lines * own;\n";
    else m += "    const uint from = tg * KPOINTS, points = min(kpoints(tess) - from, KPOINTS), prims = points;\n";
    if (lead) m += "    threadgroup kds::KeainiePrim kprims[256];\n";
    const std::string step = std::to_string(made.mesh_threads) + "u";
    m += "    if (t == 0u) m.set_primitive_count(prims);\n    for (uint i = t; i < points; i += " + step + ") {\n        const uint3 at = " +
         (corners == 3 ? "kchunk_point(tess, c, i)" : corners == 2 ? "kplace(tess, from + i / (own + 1u), 0u, i % (own + 1u))" : "kpoint(tess, from + i)") + ";\n"
         "        const kds::KeainieOut o = kds::keainie_main(patch.points, patch.constants, float3(at) / 65536.0f, patch.primitive" + args[0] + ");\n"
         "        m.set_vertex(i, kds::keainie_vertex(o));\n" + (lead ? "        kprims[i] = kds::keainie_prim(o);\n" : "") + "    }\n";
    if (lead) m += "    threadgroup_barrier(mem_flags::mem_threadgroup);\n";
    m += "    for (uint i = t; i < prims; i += " + step + ") {\n";
    if (corners == 3)
        m += std::string("        const uint3 v = kchunk_triangle(tess, c, i)") + (hs.shape == 4 ? ".xzy" : "") + ";\n"
             "        m.set_index(i * 3u, v.x);\n        m.set_index(i * 3u + 1u, v.y);\n        m.set_index(i * 3u + 2u, v.z);\n";
    else if (corners == 2) m += "        const uint3 v = uint3(i + i / own);\n        m.set_index(i * 2u, v.x);\n        m.set_index(i * 2u + 1u, v.x + 1u);\n";
    else m += "        const uint3 v = uint3(i);\n        m.set_index(i, i);\n";
    if (prim) m += std::string("        kds::KeainiePrim kp") + (lead ? " = kprims[v.x]" : "") + ";\n" + limits + "        m.set_primitive(i, kp);\n";
    m += "    }\n}\n";
    return made;
}

static void write_metal(Module &module, Shader &shader, const Options &options)
{
    Shader before = shader;
    Writer writer(module, shader, options);
    writer.write();
    if (writer.want_depth.empty()) return;
    // 有纹理被比较采样：标成深度纹理，从头重翻（这种着色器才翻两遍）
    std::set<unsigned> depth = writer.want_depth;
    shader = before;
    for (unsigned i : depth)
        if (i < shader.resources.size()) shader.resources[i].depth = true;
    Writer again(module, shader, options);
    again.depth_wanted = depth;
    again.write();
}

// 着色器模型 4、5（SHDR、SHEX 段）：段的内容是 [版本, 一共几个字, 指令…]，输入输出在单独的签名段里
static bool translate_old(const uint8_t *file, size_t size, Shader &shader, std::string &error, const Options &options)
{
    auto u32 = [&](size_t at) -> uint32_t {
        uint32_t v = 0;
        if (at + 4 <= size) memcpy(&v, file + at, 4);
        return v;
    };
    Module module;
    OldReader reader(module, shader);
    for (uint32_t i = 0; i < u32(28); i++) {
        const uint32_t at = u32(32 + 4 * i), length = u32(at + 4);
        if (at + 8ull + length > size) break;
        const uint8_t *data = file + at + 8;
        const std::string name((const char *)file + at, 4);
        if (name == "SHEX" || name == "SHDR") reader.code = data, reader.words = length / 4;
        const bool in = name == "ISGN" || name == "ISG1", out = name == "OSGN" || name == "OSG5" || name == "OSG1", patch = name == "PCSG" || name == "PSG1";
        if (!in && !out && !patch) continue;
        const bool wide = name[3] == '1', stream = wide || name[3] == '5';
        if (!reader.signature(data, length, wide ? 32 : stream ? 28 : 24, stream, in ? shader.inputs : out ? shader.outputs : shader.constants,
                              in ? reader.input_at : out ? reader.output_at : reader.constant_at)) break;
    }
    if (module.error.empty() && reader.words < 2) module.error = "没有 DXIL、SHEX、SHDR 段";
    if (!module.error.empty()) {
        error = module.error;
        return false;
    }
    const uint32_t version = reader.word(0);
    if (version >> 16 > STAGE_COMPUTE) {
        error = "认不得的着色器种类";
        return false;
    }
    shader.stage = (Stage)(version >> 16), shader.major = (version >> 4) & 15, shader.minor = version & 15;
    reader.part = options.part;
    if (!reader.program()) {
        error = module.error;
        return false;
    }
    reader.settle_inputs();
    shader.keeps_nan = true;
    number_resources(shader.resources, options);
    write_metal(module, shader, options);
    return true;
}

// 输出签名那一段（老字节码是 OSGN，DXIL 是 OSG1），一项的摆法见 shex.h 的 signature
template <class F> static void each_signature(const void *bytes, size_t size, const char *part, const F &item) // item(名字, 编号, 系统值, 分量类型)
{
    const uint8_t *file = (const uint8_t *)bytes;
    const auto u32 = [&](size_t at) -> uint32_t {
        uint32_t v = 0;
        if (at + 4 <= size) memcpy(&v, file + at, 4);
        return v;
    };
    if (size < 32 || memcmp(file, "DXBC", 4)) return;
    for (uint32_t i = 0; i < u32(28) && 36 + 4ull * i <= size; i++) {
        const size_t at = u32(32 + 4 * i), data = at + 8;
        if (data + 8 > size || memcmp(file + at, part, 3)) continue;
        const bool stream = file[at + 3] != 'N';
        const size_t one_size = file[at + 3] == '1' ? 32 : stream ? 28 : 24, first = data + u32(data + 4);
        for (uint32_t k = 0; k < u32(data) && k < 32 && first + (k + 1) * one_size <= size; k++) {
            const size_t one = first + k * one_size + (stream ? 4 : 0), name = data + u32(one);
            if (name + 10 <= size) item((const char *)file + name, u32(one + 4), u32(one + 8), u32(one + 12));
        }
    }
}
unsigned target_types(const void *bytes, size_t size)
{
    unsigned types = 0;
    each_signature(bytes, size, "OSG", [&](const char *name, uint32_t index, uint32_t, uint32_t type) {
        if (!strncasecmp(name, "SV_Target", 10) && index < 8) types |= (type >= 1 && type <= 6 ? 1 + type % 3 : 0) << (2 * index); // 1 到 3 是 32 位的无符号、有符号、小数，4 到 6 是 16 位的
    });
    return types;
}
bool reads_primitive(const void *bytes, size_t size)
{
    bool reads = false;
    each_signature(bytes, size, "ISG", [&](const char *, uint32_t, uint32_t value, uint32_t) { reads |= value == 7; }); // D3D_NAME_PRIMITIVE_ID
    return reads;
}

static bool translate_it(const void *bytes, size_t size, Shader &shader, std::string &error, const Options &options)
{
    const uint8_t *file = (const uint8_t *)bytes;
    auto u32 = [&](size_t at) -> uint32_t {
        uint32_t v = 0;
        if (at + 4 <= size) memcpy(&v, file + at, 4);
        return v;
    };
    shader = Shader();
    shader.as_function = options.function;
    shader.layer_from = options.layer_from, shader.view_from = options.view_from;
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
        if (at + 8ull > size || memcmp(file + at, "DXIL", 4)) continue;
        uint32_t part_size = u32(at + 4);
        size_t header = at + 16; // 段头 8 字节，程序版本 4 字节，长度（以 4 字节计）4 字节，然后是 DXIL 头
        if (at + 8ull + part_size > size || part_size < 24) break;
        uint32_t program = u32(at + 8), offset = u32(header + 8), code_size = u32(header + 12);
        if (memcmp(file + header, "DXIL", 4) || header + offset + code_size > size || code_size < 8) {
            error = "DXIL 头不对";
            return false;
        }
        if (program >> 16 > STAGE_COMPUTE) {
            error = "认不得的着色器种类（" + std::to_string(program >> 16) + "）"; // 6：库，7 到 12：光线追踪，13、14：网格、放大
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
        unsigned bodies = 0;
        std::vector<unsigned> with_body;
        const auto read = [&](unsigned keep) { // 读第几个函数体
            module = Module();
            Reader reader(module);
            reader.keep = keep;
            reader.bits.data = code + 4;
            reader.bits.bytes = code_size - 4;
            while (module.error.empty() && reader.bits.at + 32 <= (code_size - 4) * 8ull) {
                if (reader.bits.read(2) != 1) break; // 顶层只有块
                unsigned id = (unsigned)reader.bits.vbr(8), width = (unsigned)reader.bits.vbr(4);
                reader.bits.align32();
                if (!reader.block(id, width)) break;
            }
            bodies = reader.function_cursor, with_body = reader.with_body;
            if (module.error.empty() && bodies > 1 && shader.stage != STAGE_HULL) module.error = "不止一个函数体";
            if (module.error.empty() && module.body_function == NONE) module.error = "没有函数体";
            error = module.error;
            return error.empty();
        };
        if (!read(0)) return false;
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
            if (signatures->size() > 2) read_elements(module, (*signatures)[2], shader.constants);
        }
        for (const std::vector<Element> *list : { &shader.inputs, &shader.outputs, &shader.constants })
            for (const Element &e : *list)
                if (!e.rows || e.rows > 32 || !e.columns || e.columns > 4) { // 签名一共就 32 行、4 列
                    error = "签名的行数、列数不对";
                    return false;
                }
        if (entry->size() > 3) read_resources(module, (*entry)[3], shader.resources);
        number_resources(shader.resources, options);
        // 元数据里点名的函数是第几个函数体；空的是 NONE
        const auto body_of = [&](unsigned md) -> unsigned {
            if (md >= module.metadata.size() || module.metadata[md].kind != Metadata::Value) return NONE;
            const unsigned v = module.metadata[md].value;
            if (v >= module.values.size() || module.values[v].kind != Value::Function) return NONE;
            const auto at = std::find(with_body.begin(), with_body.end(), module.values[v].index);
            return at == with_body.end() ? NONE : (unsigned)(at - with_body.begin());
        };
        unsigned wanted = 0; // 要哪个函数体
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
                // 域着色器（kDxilDSStateTag）：域、几个控制点；外壳着色器（kDxilHSStateTag）：给整块面算数的函数、几个控制点进、几个出、域、怎么切、铺成什么
                if (tag == 2 && list && list->size() >= 2) shader.domain = (unsigned)md_int(module, (*list)[0]), shader.points_in = (unsigned)md_int(module, (*list)[1]);
                if (tag == 3 && list && list->size() >= 6) {
                    unsigned *const to[] = { &shader.points_in, &shader.points_out, &shader.domain, &shader.way, &shader.shape };
                    for (size_t d = 0; d < 5; d++) *to[d] = (unsigned)md_int(module, (*list)[d + 1]);
                    wanted = body_of(options.part ? (*list)[0] : (*entry)[0]);
                    shader.parts = 2, shader.copies = !options.part && wanted == NONE;
                }
            }
        if (shader.stage == STAGE_HULL) {
            if (!shader.parts || (wanted == NONE && !shader.copies)) {
                error = "外壳着色器的属性不对";
                return false;
            }
            if (shader.copies) { // 没有控制点函数：只要结构
                module.body.assign(1, Inst());
                module.body[0].code = 10, module.blocks = 1; // 读进来的是另一个函数的，它有几块不算
            } else if (wanted && !read(wanted)) return false;
        }
        write_metal(module, shader, options);
        return true;
    }
    return translate_old(file, size, shader, error, options);
}

// 读坏了的答 false、说为什么：一个坏的着色器不该带走整个程序，没想到的（内存不够这种）也接住
bool translate(const void *bytes, size_t size, Shader &shader, std::string &error, const Options &options)
{
    try {
        return translate_it(bytes, size, shader, error, options);
    } catch (const std::exception &e) {
        error = std::string("着色器读坏了：") + e.what();
        return false;
    }
}

} // namespace kdxil
