// SPDX-License-Identifier: MIT
// DXIL → Metal 着色语言。分三层：
//   1. 位流（Bits）：LLVM 位码的基本读法——按位从低到高读、变长整数、块、缩写（「LLVM Bitcode File Format」）；
//   2. 模块（Module）：类型表、全局值和函数、常量、元数据、函数体里的指令，值按 LLVM 的编号规则排好；
//   3. 写 Metal（Writer）：认出 dx.op 的调用（DXIL 说明里的操作码表）和普通指令，一条条写成 Metal 着色语言。
// 现在只会直线代码（一个基本块）、读输入写输出、四则运算和类型转换；别的都记进 missing，不出错误的代码。
#include "dxil.h"

#include <cstdio>
#include <cstring>
#include <map>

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
    enum Kind { Undef, Null, Int, Float, Aggregate, Data, Other } kind = Other;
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
};

struct Metadata {
    enum Kind { String, Value, Node, Other } kind = Other;
    std::string text;
    unsigned value = NONE;
    std::vector<unsigned> ops; // 节点的操作数（元数据编号，NONE 是空）
};

struct Module {
    std::vector<Type> types;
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
        case 8: t.kind = TypeKind::Pointer, t.elems = { ops.empty() ? NONE : (unsigned)ops[0] }; break;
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
        default: c.kind = Constant::Other, c.elems = ops; break;
        }
        m.values.push_back({ Value::Constant, constants_type, (unsigned)m.constants.size() });
        m.constants.push_back(c);
    }

    void module_record(unsigned code, const std::vector<uint64_t> &ops)
    {
        if (code == 1 && !ops.empty() && ops[0] != 1) m.fail("位码版本不是 1（DXIL 用相对编号）");
        if (code == 7) { // GLOBALVAR [指针类型, 是否常量, 初值…]
            m.values.push_back({ Value::Global, ops.empty() ? NONE : (unsigned)ops[0], 0 });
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
        case 6: return; // KIND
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
        case 28: {      // CMP2 [a, b, 谓词]
            unsigned b;
            if (!value_and_type(ops, slot, v, t) || !value_only(ops, slot, b) || slot >= ops.size()) return m.fail("CMP2 读坏了");
            inst.args = { v, b };
            inst.opcode = (unsigned)ops[slot];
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
            r.buffer = r.cls == CLASS_CBV || r.shape == 11 || r.shape == 12;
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
    std::string body;
    std::map<unsigned, unsigned> handles; // CreateHandle 的结果 → 第几个资源
    // 返回结构的 dx.op（读常量缓冲、采样、读缓冲）：结果放进一个向量变量，extractvalue 从里面取；读缓冲的不先读，取哪个读哪个
    struct Aggregate {
        std::string var, element; // 变量名、它的分量类型
        std::string buffer, base; // 读缓冲：缓冲名、以 4 字节计的起点
    };
    std::map<unsigned, Aggregate> aggregates;
    bool vertex_id = false, instance_id = false, thread_id = false, group_id = false, local_id = false, local_index = false;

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
                snprintf(text, sizeof text, t->bits == 64 ? "%lldl" : "%lld", (long long)(t->bits == 64 ? (int64_t)c.bits : (int64_t)(int32_t)c.bits));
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
        return "v" + std::to_string(value);
    }
    // 签名里那一项在 Metal 结构里叫什么
    static std::string field(const char *prefix, unsigned id) { return std::string(prefix) + std::to_string(id); }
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
        case 8: return "half";
        case 4: return "int";
        case 5: return "uint";
        case 1: return "bool";
        default: missing("签名里这种分量类型（" + std::to_string(e.component_type) + "）"); return "float";
        }
    }

    // 整数常量的值；零在位码里存成「空」常量。不是常量答 NONE
    uint64_t int_constant(unsigned value)
    {
        const Constant *c = m.constant(value);
        if (!c) return NONE;
        if (c->kind == Constant::Null) return 0;
        return c->kind == Constant::Int ? c->bits : NONE;
    }

    std::string resource_name(const Resource &r)
    {
        static const char *const prefix[] = { "t", "u", "cb", "smp" };
        return prefix[r.cls] + std::to_string(r.id);
    }
    std::string component(unsigned type)
    {
        switch (type) {
        case 9: return "float";
        case 8: return "half";
        case 4: return "int";
        case 5: return "uint";
        default: missing("资源的这种分量类型（" + std::to_string(type) + "）"); return "float";
        }
    }
    // 资源在 Metal 函数参数里怎么写
    std::string resource_parameter(const Resource &r)
    {
        std::string n = resource_name(r), slot = std::to_string(r.slot);
        if (r.cls == CLASS_CBV) return "constant uint4 *" + n + " [[buffer(" + slot + ")]]";
        if (r.cls == CLASS_SAMPLER) return "sampler " + n + " [[sampler(" + slot + ")]]";
        if (r.buffer) return std::string(r.cls == CLASS_UAV ? "device uint *" : "const device uint *") + n + " [[buffer(" + slot + ")]]";
        std::string kind;
        switch (r.shape) {
        case 1: kind = "texture1d"; break;
        case 2: kind = "texture2d"; break;
        case 4: kind = "texture3d"; break;
        case 5: kind = "texturecube"; break;
        case 6: kind = "texture1d_array"; break;
        case 7: kind = "texture2d_array"; break;
        case 9: kind = "texturecube_array"; break;
        default: missing("这种资源（形状 " + std::to_string(r.shape) + "）"); kind = "texture2d"; break;
        }
        std::string access = r.cls == CLASS_UAV ? ", access::read_write" : "";
        return kind + "<" + component(r.element) + access + "> " + n + " [[texture(" + slot + ")]]";
    }
    const Resource *handle(unsigned value)
    {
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
        default: missing("这种纹理的坐标（形状 " + std::to_string(r.shape) + "）"); return false;
        }
        std::string type = integer ? "uint" : "float";
        auto c = [&](unsigned i) { return integer ? "as_type<uint>(" + name(inst.args[first + i]) + ")" : name(inst.args[first + i]); };
        coord = dims == 1 ? c(0) : type + std::to_string(dims) + "(" + c(0) + ", " + c(1) + (dims == 3 ? ", " + c(2) : std::string()) + ")";
        layer.clear();
        if (array) layer = integer ? c(dims) : "uint(rint(" + c(dims) + "))"; // D3D：层号四舍五入到最近的整数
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
        return any ? ", int" + (dims > 1 ? std::to_string(dims) : std::string()) + "(" + list + ")" : "";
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
        auto arg_int = [&](size_t i) -> uint64_t { return i < inst.args.size() ? int_constant(inst.args[i]) : NONE; };
        std::string v = inst.value != NONE ? name(inst.value) : std::string();
        switch (op) {
        case 4: { // LoadInput(inputSigId, rowIndex, colIndex, gsVertexAxis)
            const Element *e = element(s.inputs, arg_int(1));
            uint64_t row = arg_int(2), column = arg_int(3);
            if (e && s.stage == STAGE_VERTEX && (e->system_value == 1 || e->system_value == 2)) {
                // SV_VertexID 和 Metal 的 vertex_id 一样从 StartVertexLocation 数起；SV_InstanceID 不算 StartInstanceLocation，Metal 的算，要减掉
                if (e->system_value == 1) vertex_id = true;
                else instance_id = true;
                body += "    " + type_name(inst.type) + " " + v + " = as_type<" + type_name(inst.type) + ">(" +
                        (e->system_value == 1 ? std::string("vid") : std::string("iid - base_iid")) + ");\n";
                return;
            }
            if (!e || row != 0 || column > 3) {
                missing("LoadInput 带行号或不是常量的");
                return;
            }
            body += "    " + type_name(inst.type) + " " + name(inst.value) + " = in." + field("i", e->id) + "[" + std::to_string(column) + "];\n";
            return;
        }
        case 5: { // StoreOutput(outputSigId, rowIndex, colIndex, value)
            const Element *e = element(s.outputs, arg_int(1));
            uint64_t row = arg_int(2), column = arg_int(3);
            if (!e || row != 0 || column > 3) {
                missing("StoreOutput 带行号或不是常量的");
                return;
            }
            body += "    out." + field("o", e->id) + "[" + std::to_string(column) + "] = " + name(inst.args[4]) + ";\n";
            return;
        }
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
            body += "    uint4 " + v + " = " + resource_name(*r) + "[as_type<uint>(" + name(inst.args[2]) + ")];\n";
            aggregates[inst.value] = { v, "uint", "", "" };
            return;
        }
        case 60:   // Sample(srv, sampler, coord0..3, offset0..2, clamp)
        case 62: { // SampleLevel(srv, sampler, coord0..3, offset0..2, LOD)
            const Resource *r = handle(inst.args[1]), *smp = handle(inst.args[2]);
            if (!r || !smp) return;
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, false, coord, layer)) return;
            if (op == 60 && !is_undef(inst.args[10])) missing("Sample 带最小细节层夹值");
            unsigned dims = r->shape == 1 || r->shape == 6 ? 1 : r->shape == 4 ? 3 : 2;
            std::string extra = (layer.empty() ? "" : ", " + layer) + (op == 62 ? ", level(" + name(inst.args[10]) + ")" : "");
            if (r->shape != 5 && r->shape != 9) extra += offsets(inst, 7, dims);
            std::string elem = component(r->element);
            body += "    " + elem + "4 " + v + " = " + resource_name(*r) + ".sample(" + resource_name(*smp) + ", " + coord + extra + ");\n";
            aggregates[inst.value] = { v, elem, "", "" };
            return;
        }
        case 66: { // TextureLoad(srv, mipLevelOrSampleCount, coord0..2, offset0..2)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            std::string coord, layer;
            if (!coordinates(*r, inst, 3, true, coord, layer)) return;
            for (unsigned i = 6; i < 9; i++)
                if (!is_undef(inst.args[i]) && int_constant(inst.args[i]) != 0) missing("TextureLoad 带偏移");
            std::string mip = r->shape == 1 || is_undef(inst.args[2]) ? "" : ", as_type<uint>(" + name(inst.args[2]) + ")";
            std::string elem = component(r->element);
            body += "    " + elem + "4 " + v + " = " + resource_name(*r) + ".read(" + coord + (layer.empty() ? "" : ", " + layer) + mip + ");\n";
            aggregates[inst.value] = { v, elem, "", "" };
            return;
        }
        case 68:   // BufferLoad(srv, index, wot)
        case 69: { // BufferStore(uav, coord0, coord1, value0..3, mask)
            const Resource *r = handle(inst.args[1]);
            if (!r) return;
            if (!r->buffer || r->cls == CLASS_CBV) {
                missing("类型缓冲（Buffer<T>）的读写");
                return;
            }
            // 结构缓冲：第几项乘一项的字节数加项内偏移；原始缓冲：直接是字节偏移。缓冲在 Metal 里按 4 字节一格
            std::string base = r->shape == 12
                                   ? "((as_type<uint>(" + name(inst.args[2]) + ") * " + std::to_string(r->stride) + "u + as_type<uint>(" + name(inst.args[3]) + ")) >> 2)"
                                   : "(as_type<uint>(" + name(inst.args[2]) + ") >> 2)";
            if (op == 68) {
                if (fn != "dx.op.bufferLoad.f32" && fn != "dx.op.bufferLoad.i32") missing(fn);
                body += "    uint " + v + " = " + base + ";\n";
                aggregates[inst.value] = { v, "uint", resource_name(*r), v };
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
            for (unsigned k = 0; k < 4; k++)
                if (mask & (1u << k))
                    body += "    " + resource_name(*r) + "[" + at + " + " + std::to_string(k) + "] = as_type<uint>(" + name(inst.args[4 + k]) + ");\n";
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
        default: missing("dx.op 第 " + std::to_string(op) + " 号"); return;
        }
    }

    void extract(const Inst &inst)
    {
        auto at = aggregates.find(inst.args.empty() ? NONE : inst.args[0]);
        if (at == aggregates.end() || inst.extra.size() != 1) {
            missing("EXTRACTVAL 这种");
            return;
        }
        const Aggregate &a = at->second;
        unsigned k = (unsigned)inst.extra[0];
        if (k > 3) {
            missing("读资源的状态位（CheckAccessFullyMapped）");
            return;
        }
        std::string type = type_name(inst.type), from;
        if (!a.buffer.empty()) from = a.buffer + "[" + a.base + " + " + std::to_string(k) + "]";
        else from = a.var + "[" + std::to_string(k) + "]";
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
        if (p <= 15) { // 浮点：1 到 6 是「有序」（有 NaN 就假），9 到 14 是「无序」（有 NaN 就真）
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
            if (p >= 34 && p <= 37 && type != "bool") result = "as_type<u" + type + ">(" + a + ") " + symbols[p - 32] + " as_type<u" + type + ">(" + b + ")";
            else result = a + " " + symbols[p - 32] + " " + b;
        } else {
            missing("比较谓词 " + std::to_string(p));
            return;
        }
        body += "    bool " + name(inst.value) + " = " + result + ";\n";
    }

    void choose(const Inst &inst)
    {
        const Type *t = m.type(inst.type);
        std::string type = type_name(inst.type);
        if (t && t->kind == TypeKind::Vector)
            body += "    " + type + " " + name(inst.value) + " = select(" + name(inst.args[2]) + ", " + name(inst.args[1]) + ", " + name(inst.args[0]) + ");\n";
        else body += "    " + type + " " + name(inst.value) + " = " + name(inst.args[0]) + " ? " + name(inst.args[1]) + " : " + name(inst.args[2]) + ";\n";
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
        if (real) result = inst.opcode == 5 || inst.opcode == 6 ? "fmod(" + a + ", " + b + ")" : a + " " + sym + " " + b;
        else if (boolean) result = a + " " + sym + " " + b;
        else {
            std::string u = "u" + type;
            auto unsig = [&](const std::string &x) { return "as_type<" + u + ">(" + x + ")"; };
            switch (inst.opcode) {
            case 0: case 1: case 2: case 3: case 5: case 10: case 11: case 12: // 按无符号算：回绕有定义
                result = "as_type<" + type + ">(" + unsig(a) + " " + sym + " " + unsig(b) + ")";
                break;
            case 7: result = "as_type<" + type + ">(" + unsig(a) + " << (" + unsig(b) + " & 31))"; break; // DXIL：移位数取低 5 位
            case 8: result = "as_type<" + type + ">(" + unsig(a) + " >> (" + unsig(b) + " & 31))"; break;
            case 9: result = a + " >> (" + b + " & 31)"; break;
            default: result = a + " " + sym + " " + b; break; // 有符号的除、余
            }
        }
        body += "    " + type + " " + name(inst.value) + " = " + result + ";\n";
    }

    void cast(const Inst &inst)
    {
        // 子号：0 trunc 1 zext 2 sext 3 fptoui 4 fptosi 5 uitofp 6 sitofp 7 fptrunc 8 fpext 9 ptrtoint 10 inttoptr 11 bitcast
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
        if (inst.opcode == 1 && type_name(m.type_of(inst.args[0])) == "bool") expr = to + "(" + from + ")";
        body += "    " + to + " " + name(inst.value) + " = " + expr + ";\n";
    }

    void instructions()
    {
        if (m.blocks > 1) missing("不止一个基本块（分支、循环）");
        for (const Inst &inst : m.body) {
            switch (inst.code) {
            case 34: {
                const Value *callee = inst.callee < m.values.size() ? &m.values[inst.callee] : nullptr;
                std::string fn = callee && callee->kind == Value::Function ? m.functions[callee->index].name : std::string();
                if (fn.rfind("dx.op.", 0) == 0) dx_op(inst, fn);
                else missing("调用 " + fn);
                break;
            }
            case 2: binop(inst); break;
            case 3: cast(inst); break;
            case 26: extract(inst); break;
            case 28: compare(inst); break;
            case 29: choose(inst); break;
            case 10: break; // 返回在外面统一写
            default: missing("位码指令 " + std::to_string(inst.code)); break;
            }
        }
    }

    // 输入输出结构
    std::string attribute(const Element &e, bool input)
    {
        unsigned index = e.indices.empty() ? 0 : e.indices[0];
        if (e.rows > 1) missing("签名里一项占几行的（数组）");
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
        default: missing("系统值 " + std::to_string(e.system_value) + "（" + e.semantic + "）"); return "";
        }
    }

    void write()
    {
        instructions();
        std::string &o = s.msl;
        o = "#include <metal_stdlib>\nusing namespace metal;\n\n";
        std::vector<std::string> parameters;
        if (s.stage == STAGE_VERTEX || s.stage == STAGE_PIXEL) {
            std::string fields;
            for (const Element &e : s.inputs) {
                if (s.stage == STAGE_VERTEX && (e.system_value == 1 || e.system_value == 2)) continue; // 顶点号、实例号是函数参数
                fields += "    " + element_type(e) + "4 " + field("i", e.id) + " " + attribute(e, true) + ";\n";
            }
            if (!fields.empty()) {
                o += "struct KeainieIn {\n" + fields + "};\n";
                parameters.push_back("KeainieIn in [[stage_in]]");
            }
            o += "struct KeainieOut {\n";
            for (const Element &e : s.outputs)
                o += "    " + element_type(e) + "4 " + field("o", e.id) + " " + attribute(e, false) + ";\n";
            o += "};\n\n";
        } else if (s.stage != STAGE_COMPUTE) {
            missing("这种着色器（" + std::to_string(s.stage) + "）");
            return;
        }
        for (const Resource &r : s.resources) parameters.push_back(resource_parameter(r));
        if (vertex_id) parameters.push_back("uint vid [[vertex_id]]");
        if (instance_id) {
            parameters.push_back("uint iid [[instance_id]]");
            parameters.push_back("uint base_iid [[base_instance]]");
        }
        if (thread_id) parameters.push_back("uint3 tid [[thread_position_in_grid]]");
        if (group_id) parameters.push_back("uint3 gid [[threadgroup_position_in_grid]]");
        if (local_id) parameters.push_back("uint3 ltid [[thread_position_in_threadgroup]]");
        if (local_index) parameters.push_back("uint lidx [[thread_index_in_threadgroup]]");
        std::string list;
        for (size_t i = 0; i < parameters.size(); i++) list += (i ? ",\n    " : "\n    ") + parameters[i];
        if (s.stage == STAGE_COMPUTE) {
            o += "kernel void keainie_main(" + list + ")\n{\n" + body + "}\n";
            return;
        }
        const char *kind = s.stage == STAGE_VERTEX ? "vertex" : "fragment";
        o += std::string(kind) + " KeainieOut keainie_main(" + list + ")\n{\n    KeainieOut out = {};\n";
        o += body;
        o += "    return out;\n}\n";
    }
};

} // namespace

bool translate(const void *bytes, size_t size, Shader &shader, std::string &error)
{
    const uint8_t *file = (const uint8_t *)bytes;
    auto u32 = [&](size_t at) -> uint32_t {
        uint32_t v = 0;
        if (at + 4 <= size) memcpy(&v, file + at, 4);
        return v;
    };
    shader = Shader();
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
        // 属性是一串 [标签, 值]：标签 4 是计算着色器一组几个线程
        if (const std::vector<unsigned> *properties = entry->size() > 4 ? md_node(module, (*entry)[4]) : nullptr)
            for (size_t k = 0; k + 1 < properties->size(); k += 2)
                if (md_int(module, (*properties)[k]) == 4)
                    if (const std::vector<unsigned> *threads = md_node(module, (*properties)[k + 1]))
                        for (size_t d = 0; d < 3 && d < threads->size(); d++) shader.threads[d] = (unsigned)md_int(module, (*threads)[d]);
        Writer writer{ module, shader, {}, {}, {} };
        writer.write();
        return true;
    }
    error = "没有 DXIL 段";
    return false;
}

} // namespace kdxil
