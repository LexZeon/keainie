// SPDX-License-Identifier: MIT
// 老字节码（着色器模型 4、5，fxc 编的，容器里是 SHEX 或 SHDR 段）→ 和 DXIL 一样的指令表，后面的翻译（Writer）全是同一份。只在 dxil.cpp 里用。
// 依据：指令做什么照微软公开的 D3D11.3 功能规格第 22 章；字节怎么摆是拿 fxc 自己的列表（/Fc /No 给每条指令标出字节偏移）和编出来的
// 文件对着读的（tools/d3d12-probe/ask.sh fxc、shaders/old.hlsl），不看微软的头文件和实现。
//
// 老字节码是寄存器机：r#、x#、v#、o# 都是四个 32 位分量，不分整数小数。这里一边读一边改成单赋值：每个分量当一个变量，汇合的地方补 PHI
// （Braun 等人的「Simple and Efficient Construction of Static Single Assignment Form」），小数、整数之间照位转。
#pragma once

struct OldOperand {
    unsigned kind = 0, count = 0, mode = 0; // 种类；几个分量（0、1、4）；四个分量的怎么选：0 写掩码、1 重排、2 只取一个
    unsigned mask = 0;
    unsigned pick[4] = { 0, 1, 2, 3 };
    unsigned dims = 0;
    struct Index {
        uint32_t base = 0;
        int relative = -1; // 加上哪个操作数（OldReader::nested 里的下标）
    } index[3];
    bool negative = false, absolute = false;
    unsigned row = NONE; // 按下标写的目标：下标在动手写之前先算好（写的可能就是下标用的那个寄存器）
    uint32_t number[4] = { 0, 0, 0, 0 };
    unsigned component(unsigned c) const { return count == 4 ? pick[c] : 0; }
    const Index &last() const { return index[dims ? dims - 1 : 0]; } // 最后一维：第几个寄存器、第几行
};

struct OldReader {
    // 操作数的种类
    enum { TEMP = 0, INPUT = 1, OUTPUT = 2, ARRAY = 3, NUMBER = 4, NUMBER64 = 5, SAMPLER = 6, RESOURCE = 7, BUFFER = 8, TABLE = 9, PRIMITIVE = 11, DEPTH = 12,
           NOTHING = 13, RASTERIZER = 14, MASK = 15, STREAM = 16, WRITABLE = 30, SHARED = 31, THREAD = 32, GROUP = 33, THREAD_IN_GROUP = 34, COVERAGE = 35,
           THREAD_INDEX = 36, GS_INSTANCE = 37, DEPTH_GREATER = 38, DEPTH_LESS = 39,
           POINT = 22, FORK_ROUND = 23, JOIN_ROUND = 24, POINT_IN = 25, POINT_OUT = 26, CONSTANTS = 27, PLACE = 28 }; // 曲面细分：第几个控制点、这一段第几遍、进来的和出去的控制点、整块面的数、域里哪个位置
    enum Want { ANY, REAL, WHOLE };

    Module &m;
    Shader &s;
    const uint8_t *code = nullptr;
    size_t words = 0, at = 0;
    bool strict = true; // 程序没说可以换次序算（refactoringAllowed）
    OldReader(Module &module, Shader &shader) : m(module), s(shader) {}

    uint32_t word(size_t i) const
    {
        uint32_t v = 0;
        if (i < words) memcpy(&v, code + 4 * i, 4);
        return v;
    }
    void missing(const std::string &what)
    {
        for (const std::string &had : s.missing)
            if (had == what) return;
        s.missing.push_back(what);
    }

    // ---- 类型、常量、函数 ----
    unsigned type_void = NONE, type_int = NONE, type_real = NONE, type_bool = NONE, type_long = NONE, type_ints = NONE, type_reals = NONE;
    unsigned scalar(TypeKind kind, unsigned bits = 0)
    {
        Type t;
        t.kind = kind, t.bits = bits;
        return m.find_type(t);
    }
    unsigned compound(TypeKind kind, std::vector<unsigned> elems, uint64_t count = 0, unsigned bits = 0)
    {
        Type t;
        t.kind = kind, t.count = count, t.bits = bits, t.elems = elems;
        return m.find_type(t);
    }
    void common_types()
    {
        type_void = scalar(TypeKind::Void), type_int = scalar(TypeKind::Int, 32), type_real = scalar(TypeKind::Float), type_bool = scalar(TypeKind::Int, 1);
        type_long = scalar(TypeKind::Int, 64);
        type_ints = compound(TypeKind::Struct, { type_int, type_int, type_int, type_int, type_int });
        type_reals = compound(TypeKind::Struct, { type_real, type_real, type_real, type_real, type_int });
    }
    std::map<std::pair<unsigned, uint64_t>, unsigned> constants;
    unsigned constant(unsigned type, Constant::Kind kind, uint64_t bits)
    {
        const auto key = std::make_pair(type * 8 + (kind == Constant::Undef ? 1u : 0u), bits);
        auto had = constants.find(key);
        if (had != constants.end()) return had->second;
        Constant c;
        c.kind = kind, c.bits = bits;
        m.values.push_back({ Value::Constant, type, (unsigned)m.constants.size() });
        m.constants.push_back(c);
        return constants[key] = (unsigned)m.values.size() - 1;
    }
    unsigned whole(uint32_t v) { return constant(type_int, Constant::Int, (uint64_t)(int64_t)(int32_t)v); }
    unsigned real(uint32_t bits) { return constant(type_real, Constant::Float, bits); }
    unsigned truth(bool v) { return constant(type_bool, Constant::Int, v ? ~0ull : 0); }
    unsigned undefined(unsigned type) { return constant(type, Constant::Undef, 0); }
    bool is_undefined(unsigned v) const { return m.constant(v) && m.constant(v)->kind == Constant::Undef; }
    bool is_number(unsigned v, uint32_t &bits) const
    {
        const Constant *c = m.constant(v);
        if (!c || (c->kind != Constant::Int && c->kind != Constant::Float)) return false;
        bits = (uint32_t)c->bits;
        return true;
    }
    std::map<std::string, unsigned> functions;
    unsigned function(const std::string &name)
    {
        auto had = functions.find(name);
        if (had != functions.end()) return had->second;
        Function f;
        f.name = name, f.value = (unsigned)m.values.size();
        m.values.push_back({ Value::Function, type_void, (unsigned)m.functions.size() });
        m.functions.push_back(f);
        return functions[name] = f.value;
    }

    // ---- 基本块和单赋值 ----
    struct Block {
        std::vector<unsigned> pred;
        bool sealed = true, ended = false; // sealed：不会再有新的来路
        std::unordered_map<unsigned, unsigned> now; // 变量 → 这一块里现在是哪个值
        std::vector<std::pair<unsigned, size_t>> open; // 没封口时补的 PHI：变量、phis 里第几个
        std::vector<Inst> phis, insts;
        std::unordered_map<uint64_t, unsigned> made; // 这一块里做过的照位转换、取过的句柄和常量
    };
    std::vector<Block> blocks;
    std::vector<unsigned> order; // 块按开始写的先后
    unsigned now = 0;
    std::unordered_map<unsigned, unsigned> forward; // 用不着的 PHI → 它其实是哪个值
    unsigned settled(unsigned v)
    {
        for (auto f = forward.find(v); f != forward.end(); f = forward.find(v)) v = f->second;
        return v;
    }
    unsigned new_block(bool sealed = true)
    {
        blocks.emplace_back();
        blocks.back().sealed = sealed;
        return (unsigned)blocks.size() - 1;
    }
    bool alive(unsigned b) const { return b == 0 || !blocks[b].pred.empty(); }
    bool writing() const { return !blocks[now].ended && alive(now); }
    void begin(unsigned b) { now = b, order.push_back(b); }
    void link(unsigned from, unsigned to)
    {
        std::vector<unsigned> &p = blocks[to].pred;
        if (std::find(p.begin(), p.end(), from) == p.end()) p.push_back(from);
    }
    void jump(unsigned to)
    {
        if (!writing()) return;
        Inst i;
        i.code = 11, i.extra = { to };
        blocks[now].insts.push_back(i), blocks[now].ended = true;
        link(now, to);
    }
    void branch(unsigned condition, unsigned yes, unsigned no)
    {
        if (!writing()) return;
        Inst i;
        i.code = 11, i.args = { condition }, i.extra = { yes, no };
        blocks[now].insts.push_back(i), blocks[now].ended = true;
        link(now, yes), link(now, no);
    }
    unsigned result(Inst &i, unsigned type)
    {
        i.type = type, i.value = (unsigned)m.values.size();
        m.values.push_back({ Value::Instruction, type, 0 });
        return i.value;
    }
    unsigned add(Inst i, unsigned type = NONE)
    {
        const unsigned v = type == NONE ? NONE : result(i, type);
        blocks[now].insts.push_back(i);
        return v;
    }
    unsigned make(unsigned code, unsigned opcode, unsigned type, const std::vector<unsigned> &args, bool exact = false)
    {
        Inst i;
        i.code = code, i.opcode = opcode, i.args = args, i.exact = exact;
        return add(i, type);
    }
    // dx.op 那样的调用
    unsigned call(const std::string &name, unsigned op, unsigned type, std::vector<unsigned> args, bool exact = false)
    {
        Inst i;
        i.code = 34, i.callee = function("dx.op." + name), i.exact = exact;
        args.insert(args.begin(), whole(op));
        i.args = args;
        return add(i, type);
    }
    // 照位转成整数，放在 b 这一块的末尾（已经写了跳转的话放在跳转前面）
    unsigned whole_at_end(unsigned v, unsigned b)
    {
        uint32_t bits;
        if (is_undefined(v)) return undefined(type_int);
        if (is_number(v, bits)) return whole(bits);
        if (m.type_of(v) == type_int) return v;
        const uint64_t key = (uint64_t)v << 2 | 1;
        auto had = blocks[b].made.find(key);
        if (had != blocks[b].made.end()) return had->second;
        Inst i;
        i.code = 3, i.opcode = 11, i.args = { v };
        const unsigned made = result(i, type_int);
        std::vector<Inst> &list = blocks[b].insts;
        list.insert(blocks[b].ended ? list.end() - 1 : list.end(), i);
        return blocks[b].made[key] = made;
    }
    size_t new_phi(unsigned b)
    {
        Inst i;
        i.code = 16;
        result(i, type_int);
        blocks[b].phis.push_back(i);
        return blocks[b].phis.size() - 1;
    }
    // 汇合处的 PHI 从各条来路取值。取的时候又碰到别的汇合处，先记在单子上，由最外面这一层补：几千个分支连着时一层套一层会把栈用光
    struct Hole {
        unsigned block, variable;
        size_t phi;
    };
    std::vector<Hole> holes;
    bool filling = false;
    void fill(unsigned b, unsigned variable, size_t phi)
    {
        holes.push_back({ b, variable, phi });
        if (filling) return;
        filling = true;
        while (!holes.empty()) {
            const Hole hole = holes.back();
            holes.pop_back();
            const std::vector<unsigned> from = blocks[hole.block].pred;
            for (unsigned p : from) {
                const unsigned v = whole_at_end(read(hole.variable, p), p);
                Inst &one = blocks[hole.block].phis[hole.phi];
                one.args.push_back(v), one.extra.push_back(p);
            }
        }
        filling = false;
    }
    void seal(unsigned b)
    {
        blocks[b].sealed = true;
        for (size_t k = 0; k < blocks[b].open.size(); k++) fill(b, blocks[b].open[k].first, blocks[b].open[k].second);
        blocks[b].open.clear();
    }
    // 变量在 b 这一块末尾是哪个值。一直只有一条来路的往前找，不递归：没有分支的程序也可能切成几千块
    unsigned read(unsigned variable, unsigned b)
    {
        std::vector<unsigned> through;
        unsigned v = NONE;
        for (;;) {
            auto had = blocks[b].now.find(variable);
            if (had != blocks[b].now.end()) {
                v = settled(had->second);
                break;
            }
            if (!blocks[b].sealed) {
                const size_t phi = new_phi(b);
                blocks[b].open.push_back({ variable, phi });
                v = blocks[b].now[variable] = blocks[b].phis[phi].value;
                break;
            }
            if (blocks[b].pred.empty()) {
                v = undefined(type_int);
                break;
            }
            if (blocks[b].pred.size() > 1) {
                const size_t phi = new_phi(b);
                v = blocks[b].now[variable] = blocks[b].phis[phi].value;
                fill(b, variable, phi);
                break;
            }
            through.push_back(b);
            b = blocks[b].pred[0];
        }
        for (unsigned one : through) blocks[one].now[variable] = v;
        return v;
    }
    void write(unsigned variable, unsigned value) { blocks[now].now[variable] = value; }

    // ---- 照位转换、条件 ----
    std::unordered_map<unsigned, unsigned> truths; // 全 1 或 0 的整数 → 它是哪个真假值摊开的
    unsigned as_whole(unsigned v) { return whole_at_end(v, now); }
    unsigned as_real(unsigned v)
    {
        uint32_t bits;
        if (is_undefined(v)) return undefined(type_real);
        if (is_number(v, bits)) return real(bits);
        if (m.type_of(v) == type_real) return v;
        unsigned &had = blocks[now].made[(uint64_t)v << 2 | 2];
        if (!had) {
            const unsigned made = make(3, 11, type_real, { v });
            return blocks[now].made[(uint64_t)v << 2 | 2] = made;
        }
        return had;
    }
    unsigned as(unsigned v, Want want) { return want == REAL ? as_real(v) : want == WHOLE ? as_whole(v) : v; }
    unsigned as_truth(unsigned v)
    {
        auto known = truths.find(v);
        if (known != truths.end()) return known->second;
        uint32_t bits;
        if (is_number(v, bits)) return truth(bits != 0);
        return make(28, 33, type_bool, { as_whole(v), whole(0) });
    }
    unsigned spread(unsigned condition) // 真是全 1，假是 0
    {
        const unsigned v = make(3, 2, type_int, { condition });
        truths[v] = condition;
        return v;
    }

    // ---- 操作数 ----
    std::vector<OldOperand> nested;
    OldOperand operand(size_t &p, unsigned depth = 0)
    {
        OldOperand o;
        if (depth > 4) return m.fail("老字节码的下标套得太深"), o;
        uint32_t t = word(p++);
        o.count = (t & 3) == 2 ? 4 : t & 3;
        if ((t & 3) == 3) missing("老字节码：操作数超过四个分量");
        o.mode = (t >> 2) & 3;
        if (o.count == 4 && o.mode == 0) o.mask = (t >> 4) & 15;
        else if (o.count == 4 && o.mode == 1)
            for (unsigned c = 0; c < 4; c++) o.pick[c] = (t >> (4 + 2 * c)) & 3;
        else if (o.count == 4)
            for (unsigned c = 0; c < 4; c++) o.pick[c] = (t >> 4) & 3;
        o.kind = (t >> 12) & 255, o.dims = (t >> 20) & 3;
        for (bool more = t >> 31; more && p < words;) { // 扩展字：低 6 位是 1 的是取负（第 6 位）、取绝对值（第 7 位）、最低精度、下标各线程不一样
            const uint32_t e = word(p++);
            if ((e & 63) == 1) o.negative |= (e >> 6) & 1, o.absolute |= (e >> 7) & 1;
            more = e >> 31;
        }
        for (unsigned d = 0; d < o.dims; d++) {
            const unsigned how = (t >> (22 + 3 * d)) & 7; // 0 立即数、1 64 位的、2 只有操作数、3 立即数加操作数
            if (how == 1 || how > 3) missing("老字节码：64 位的下标");
            if (how == 0 || how == 3) o.index[d].base = word(p++);
            if (how == 2 || how == 3) {
                const OldOperand inner = operand(p, depth + 1);
                o.index[d].relative = (int)nested.size();
                nested.push_back(inner);
            }
        }
        if (o.kind == NUMBER)
            for (unsigned c = 0; c < o.count; c++) o.number[c] = word(p++);
        if (o.kind == NUMBER && o.count == 1) o.number[1] = o.number[2] = o.number[3] = o.number[0];
        if (o.kind == NUMBER64) p += o.count, missing("老字节码：双精度（Metal 没有）");
        return o;
    }
    unsigned index_value(const OldOperand::Index &i)
    {
        if (i.relative < 0) return whole(i.base);
        const unsigned v = source(nested[(size_t)i.relative], 0, WHOLE);
        return i.base ? sum(v, whole(i.base)) : v;
    }

    // ---- 声明 ----
    unsigned part = 0; // 外壳着色器读哪一段（Options::part）
    struct Wide { unsigned first, count, kind; }; // dcl_indexrange：从第几个寄存器起几个，会按算出来的下标读写
    std::vector<Wide> ranges;
    struct Array { unsigned value, rows, columns; };
    std::map<unsigned, Array> arrays; // x#
    struct Shared { unsigned value, bytes, stride; };
    std::map<unsigned, Shared> shared; // g#
    unsigned table = NONE, table_rows = 0; // 常量表（icb）
    std::map<unsigned, unsigned> input_mode; // v# 的寄存器 * 4 + 分量 → 插值方式

    static unsigned shape_of(unsigned dimension) // 声明里的维度 → DXIL 的 ResourceKind
    {
        static const unsigned shapes[] = { 0, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9 };
        return dimension < 11 ? shapes[dimension] : 0;
    }
    static unsigned element_of(unsigned returns) // 声明里的分量类型 → DXIL 的 ComponentType
    {
        switch (returns & 15) {
        case 1: return 14; // unorm
        case 2: return 13; // snorm
        case 3: return 4;
        case 4: return 5;
        default: return 9;
        }
    }
    // 资源的声明。5.0：一维下标，就是寄存器号；5.1：三维，[编号, 头一个, 最后一个]，寄存器空间在最后
    void declare(ResourceClass cls, const OldOperand &o, unsigned shape, unsigned element, unsigned stride, uint32_t space, bool shared = false)
    {
        Resource r;
        r.shared = cls == CLASS_UAV && shared;
        r.cls = cls, r.shape = shape, r.element = element, r.stride = stride;
        r.id = r.lower = o.index[0].base;
        if (o.dims == 3) {
            r.lower = o.index[1].base, r.space = space;
            r.count = o.index[2].base == 0xffffffff ? 0xffffffff : o.index[2].base - r.lower + 1;
        }
        r.buffer = cls == CLASS_CBV || shape == 11 || shape == 12;
        s.resources.push_back(r);
    }
    unsigned array_pointer(unsigned elements, unsigned space) { return compound(TypeKind::Pointer, { compound(TypeKind::Array, { type_int }, elements) }, 0, space); }
    unsigned global(unsigned elements, unsigned space, unsigned init)
    {
        Global g;
        g.type = compound(TypeKind::Array, { type_int }, elements), g.space = space, g.constant = init != NONE, g.init = init;
        m.values.push_back({ Value::Global, array_pointer(elements, space), (unsigned)m.globals.size() });
        m.globals.push_back(g);
        return (unsigned)m.values.size() - 1;
    }
    enum : uint32_t { GLC = 1u << 16 }; // dcl_uav_*_glc：全局一致
    bool declaration(unsigned op, uint32_t token, size_t p, size_t end)
    {
        const unsigned flags = (token >> 11) & 0x1fff;
        switch (op) {
        case 88: { // dcl_resource
            const OldOperand o = operand(p);
            const uint32_t returns = word(p++);
            const unsigned shape = shape_of(flags & 31);
            if (!shape) missing("老字节码：这种资源（维度 " + std::to_string(flags & 31) + "）");
            declare(CLASS_SRV, o, shape, element_of(returns), 0, word(p));
            return true;
        }
        case 89: { // dcl_constantbuffer：5.0 是 cb槽[几行]；5.1 后面跟行数、空间
            OldOperand o = operand(p);
            const uint32_t rows = o.dims == 3 ? word(p++) : o.index[1].base;
            declare(CLASS_CBV, o, 13, 0, rows * 16, word(p));
            return true;
        }
        case 90: { // dcl_sampler
            const OldOperand o = operand(p);
            declare(CLASS_SAMPLER, o, 14, 0, 0, word(p));
            return true;
        }
        case 91: { // dcl_indexrange
            const OldOperand o = operand(p);
            ranges.push_back({ o.last().base, std::min(word(p), 64u), o.kind }); // 寄存器一共就几十个
            // 给整块面算数的一段会跑几遍，一遍写一个：没写到的要留着前面写的，先读进来
            if (o.kind == OUTPUT && s.stage == STAGE_HULL && part)
                for (unsigned place = ranges.back().first * 4; place < (ranges.back().first + ranges.back().count) * 4; place++)
                    if ((o.mask >> (place & 3) & 1) && constant_at.count(place)) write(OUTPUTS + place, input(CONSTANTS, place, undefined(type_int)));
            return true;
        }
        case 92: s.gs_topology = flags & 127; return true;
        case 93: s.gs_input = flags & 63; return true;
        case 94: s.gs_max_vertices = word(p); return true;
        case 101: case 102: case 103: { // 输出：看签名段就够了；给整块面算数的，几段写的是同一份，记下这一段写哪几个
            const OldOperand o = operand(p);
            if (s.stage == STAGE_HULL && part && o.kind == OUTPUT)
                for (unsigned c = 0; c < 4; c++)
                    if (o.mask >> c & 1) own_constants.insert(o.last().base * 4 + c);
            return true;
        }
        case 95: case 96: case 97: return true; // 输入：也一样
        case 98: case 99: case 100: { // 像素着色器的输入：插值方式和 DXIL 的编号一样
            const OldOperand o = operand(p);
            for (unsigned c = 0; c < 4; c++)
                if (o.mask & (1u << c)) input_mode[o.index[0].base * 4 + c] = flags & 15;
            return true;
        }
        case 104: return true; // dcl_temps
        case 105: { // dcl_indexableTemp x#[行数]，几个分量：线程自己的数组
            const unsigned which = word(p), rows = word(p + 1), columns = word(p + 2);
            if (!rows || rows > 4096 || !columns || columns > 4) return m.fail("dcl_indexableTemp 不对");
            Inst i;
            i.code = 19, i.args = { whole(1) };
            arrays[which] = { add(i, array_pointer(rows * columns, 0)), rows, columns };
            return true;
        }
        case 106: // dcl_globalFlags
            strict = !(flags & 1);
            s.early = s.stage == STAGE_PIXEL && (flags & 4);
            return true;
        case 143: { // dcl_stream
            const OldOperand o = operand(p);
            if (o.index[0].base) missing("几何着色器往第 0 路以外的流输出");
            return true;
        }
        case 155: // dcl_thread_group
            for (unsigned d = 0; d < 3; d++) s.threads[d] = word(p + d);
            return true;
        case 156: { // dcl_uav_typed
            const OldOperand o = operand(p);
            const uint32_t returns = word(p++);
            const unsigned shape = shape_of(flags & 31);
            if (!shape) missing("老字节码：这种可读写资源（维度 " + std::to_string(flags & 31) + "）");
            declare(CLASS_UAV, o, shape, element_of(returns), 0, word(p), token & GLC);
            return true;
        }
        case 157: case 161: { // dcl_uav_raw、dcl_resource_raw
            const OldOperand o = operand(p);
            declare(op == 157 ? CLASS_UAV : CLASS_SRV, o, 11, 0, 0, word(p), token & GLC);
            return true;
        }
        case 158: case 162: { // dcl_uav_structured、dcl_resource_structured
            const OldOperand o = operand(p);
            const uint32_t stride = word(p++);
            if (!stride) return m.fail("结构缓冲一项 0 字节");
            declare(op == 158 ? CLASS_UAV : CLASS_SRV, o, 12, 0, stride, word(p), token & GLC);
            return true;
        }
        case 159: case 160: { // dcl_tgsm_raw、dcl_tgsm_structured
            const OldOperand o = operand(p);
            const uint32_t stride = op == 160 ? word(p++) : 0, bytes = op == 160 ? stride * word(p) : word(p);
            if (!bytes || bytes > 65536 || (bytes & 3)) return m.fail("组共享内存的大小不对");
            shared[o.index[0].base] = { global(bytes / 4, 3, NONE), bytes, stride };
            return true;
        }
        case 206: s.gs_instances = std::max(1u, word(p)); return true;
        case 113: return true; // hs_decls：后面是几段共用的声明
        case 147: s.points_in = flags & 63; return true;
        case 148: s.points_out = flags & 63; return true;
        case 149: s.domain = flags & 3; return true;
        case 150: s.way = flags & 7; return true;
        case 151: s.shape = flags & 7; return true;
        case 152: return true; // 最大细分数：编译器自己加了夹的指令
        case 153: case 154: s.times = word(p); return true; // hs_fork_phase、hs_join_phase 跑几遍
        case 58: return true; // nop
        case 53: // 夹带的数据：第 11 位起是哪一种，3 是常量表
            if (token >> 11 == 3) {
                Constant c;
                c.kind = Constant::Data;
                for (; p < end; p++) c.elems.push_back((uint64_t)(int64_t)(int32_t)word(p));
                table_rows = (unsigned)c.elems.size() / 4;
                c.elems.resize(table_rows * 4 + 4, 0); // 多一行 0：下标过界的读到它（规格 7.5.1：和常量缓冲一样）
                m.values.push_back({ Value::Constant, compound(TypeKind::Array, { type_int }, c.elems.size()), (unsigned)m.constants.size() });
                m.constants.push_back(c);
                table = global((unsigned)m.constants.back().elems.size(), 0, (unsigned)m.values.size() - 1);
            }
            return true;
        default: return false;
        }
    }

    // ---- 签名 ----
    std::map<unsigned, std::pair<unsigned, unsigned>> input_at, output_at, constant_at; // 寄存器 * 4 + 分量 → 第几项、项里第几个分量
    std::set<unsigned> own_constants; // 给整块面算数的这一段声明了要写的：别的是别的段写好的，不许碰（探针 tess_old_rich）
    static unsigned system_value(unsigned name, const std::string &semantic) // D3D_NAME → DXIL 的 SemanticKind
    {
        switch (name) {
        case 1: return 3;   // 位置
        case 2: return 6;   // 剪裁距离
        case 3: return 7;   // 剔除距离
        case 4: return 4;   // 渲染目标层号
        case 5: return 5;   // 视口号
        case 6: return 1;   // 顶点号
        case 7: return 10;  // 图元号
        case 8: return 2;   // 实例号
        case 9: return 13;  // 正反面
        case 10: return 12; // 第几个采样点
        }
        // 像素着色器的输出在签名里没有编号，按名字认
        static const struct { const char *name; unsigned kind; } names[] = { { "SV_Target", 16 }, { "SV_Depth", 17 }, { "SV_DepthLessEqual", 18 },
                                                                             { "SV_DepthGreaterEqual", 19 }, { "SV_Coverage", 14 }, { "SV_StencilRef", 20 },
                                                                             { "SV_TessFactor", 25 }, { "SV_InsideTessFactor", 26 } };
        for (const auto &n : names)
            if (same_name(semantic, n.name)) return n.kind;
        return 0;
    }
    // 段的内容：[几项, 从哪起]；一项 [流?, 名字的位置, 编号, 系统值, 分量类型, 寄存器, 掩码, 最低精度?]
    bool signature(const uint8_t *data, size_t size, unsigned item, bool stream, std::vector<Element> &list, std::map<unsigned, std::pair<unsigned, unsigned>> &where)
    {
        auto u32 = [&](size_t i) {
            uint32_t v = 0;
            if (i + 4 <= size) memcpy(&v, data + i, 4);
            return v;
        };
        const uint32_t n = u32(0), first = u32(4);
        if (size < 8 || n > 256 || first + (uint64_t)n * item > size) return m.fail("签名段不对");
        for (uint32_t k = 0; k < n; k++) {
            const size_t f = first + k * item + (stream ? 4 : 0);
            if (stream && u32(f - 4)) {
                missing("几何着色器往第 0 路以外的流输出");
                continue;
            }
            Element e;
            e.id = k;
            for (size_t c = u32(f); c < size && data[c]; c++) e.semantic += (char)data[c];
            e.indices = { u32(f + 4) };
            e.system_value = system_value(u32(f + 8), e.semantic);
            const uint32_t type = u32(f + 12), place = u32(f + 16), mask = u32(f + 20) & 15;
            e.component_type = type == 1 ? 5 : type == 2 ? 4 : 9;
            e.start_row = place;
            while (e.start_column < 3 && !(mask & (1u << e.start_column))) e.start_column++;
            e.columns = 0;
            for (unsigned c = e.start_column; c < 4 && (mask & (1u << c)); c++) {
                if (place < 256) where[place * 4 + c] = { (unsigned)list.size(), e.columns };
                e.columns++;
            }
            if (!e.columns) return m.fail("签名里有一项一个分量都没有");
            list.push_back(e);
        }
        return true;
    }
    static unsigned special(unsigned kind) // 没有寄存器号的输出 → SemanticKind
    {
        return kind == DEPTH ? 17 : kind == DEPTH_LESS ? 18 : kind == DEPTH_GREATER ? 19 : kind == MASK ? 14 : 0;
    }
    enum : unsigned { OUTPUTS = 1u << 20, SPECIALS = 1u << 21 };

    // ---- 读一个分量 ----
    unsigned sum(unsigned a, unsigned b) { return make(2, 0, type_int, { a, b }); }
    unsigned times(unsigned a, uint32_t by)
    {
        uint32_t bits;
        if (is_number(a, bits)) return whole(bits * by);
        return by == 1 ? a : make(2, 2, type_int, { a, whole(by) });
    }
    unsigned plus(unsigned a, uint32_t more)
    {
        uint32_t bits;
        if (is_number(a, bits)) return whole(bits + more);
        return more ? sum(a, whole(more)) : a;
    }
    unsigned choose(unsigned condition, unsigned yes, unsigned no) { return make(29, 0, m.type_of(yes), { condition, yes, no }); }
    unsigned equal(unsigned a, unsigned b) { return make(28, 32, type_bool, { a, b }); }
    const std::map<unsigned, std::pair<unsigned, unsigned>> &places_of(unsigned kind) const { return kind == POINT_OUT ? output_at : kind == CONSTANTS ? constant_at : input_at; }
    unsigned input(unsigned kind, unsigned place, unsigned axis) // 读输入寄存器：kind 是哪一种，axis 是第几个顶点、控制点
    {
        const auto e = places_of(kind).find(place);
        if (e == places_of(kind).end()) {
            missing("老字节码：读的输入签名里没有");
            return whole(0);
        }
        const Element &one = (kind == POINT_OUT ? s.outputs : kind == CONSTANTS ? s.constants : s.inputs)[e->second.first];
        const bool number = one.component_type == 9;
        const std::string name = kind == POINT_OUT ? "loadOutputControlPoint" : kind == CONSTANTS ? "loadPatchConstant" : "loadInput";
        std::vector<unsigned> args = { whole(one.id), whole(0), whole(e->second.second) };
        if (kind != CONSTANTS) args.push_back(axis);
        return call(name + (number ? ".f32" : ".i32"), kind == POINT_OUT ? 103 : kind == CONSTANTS ? 104 : 4, number ? type_real : type_int, args);
    }
    // 按算出来的下标挑寄存器：下标落在哪个 dcl_indexrange 里就一个个比
    const Wide *range_of(const OldOperand::Index &i, unsigned kind) const
    {
        for (const Wide &w : ranges)
            if (w.kind == kind && i.base >= w.first && i.base < w.first + w.count) return &w;
        return nullptr;
    }
    unsigned pointer(unsigned base, unsigned space, unsigned index)
    {
        Inst i;
        i.code = 43, i.args = { base, whole(0), index }, i.opcode = 1;
        return add(i, compound(TypeKind::Pointer, { type_int }, 0, space));
    }
    unsigned at_least_none(unsigned index, unsigned count) // 过界的都算第 count 个
    {
        uint32_t bits;
        if (is_number(index, bits)) return whole(std::min(bits, count));
        return call("binary.i32", 40, type_int, { index, whole(count) });
    }
    // 取句柄。5.0：寄存器号就是编号；5.1：[编号, 寄存器号]
    unsigned handle(const OldOperand &o)
    {
        const ResourceClass cls = o.kind == RESOURCE ? CLASS_SRV : o.kind == WRITABLE ? CLASS_UAV : o.kind == BUFFER ? CLASS_CBV : CLASS_SAMPLER;
        const bool ranged = o.kind == BUFFER ? o.dims == 3 : o.dims == 2;
        if (!ranged && o.index[0].relative >= 0) missing("老字节码：着色器模型 5.0 按算出来的下标挑资源"); // HLSL 写不出来（fxc 报 X3512），要 5.1
        const unsigned index = ranged ? index_value(o.index[1]) : whole(o.index[0].base);
        const uint64_t key = (uint64_t)index << 34 | (uint64_t)(o.index[0].base & 0xffff) << 8 | (uint64_t)cls << 4 | 3;
        auto had = blocks[now].made.find(key);
        if (had != blocks[now].made.end()) return had->second;
        const unsigned v = call("createHandle", 57, type_int, { whole(cls), whole(o.index[0].base), index, truth(false) });
        return blocks[now].made[key] = v;
    }
    const Resource *resource(const OldOperand &o) const
    {
        const ResourceClass cls = o.kind == RESOURCE ? CLASS_SRV : o.kind == WRITABLE ? CLASS_UAV : CLASS_SAMPLER;
        for (const Resource &r : s.resources)
            if (r.cls == cls && r.id == o.index[0].base) return &r;
        return nullptr;
    }
    unsigned extract(unsigned from, unsigned k, unsigned type)
    {
        Inst i;
        i.code = 26, i.args = { from }, i.extra = { k };
        return add(i, type);
    }
    unsigned raw_component(const OldOperand &o, unsigned c, Want want)
    {
        const unsigned p = o.component(c);
        switch (o.kind) {
        case NUMBER: return want == REAL ? real(o.number[o.count == 4 ? c : 0]) : whole(o.number[o.count == 4 ? c : 0]);
        case TEMP: return read(o.index[0].base * 4 + p, now);
        case ARRAY: {
            const auto a = arrays.find(o.index[0].base);
            if (a == arrays.end() || p >= a->second.columns) break;
            const unsigned row = index_value(o.index[1]), at = pointer(a->second.value, 0, plus(times(row, a->second.columns), p));
            return make(20, 0, type_int, { at });
        }
        case TABLE: {
            if (table == NONE) break;
            const unsigned row = at_least_none(index_value(o.index[0]), table_rows);
            uint32_t bits;
            if (is_number(row, bits)) return whole((uint32_t)m.constants[m.values[m.globals[m.values[table].index].init].index].elems[bits * 4 + p]);
            return make(20, 0, type_int, { pointer(table, 0, plus(times(row, 4), p)) });
        }
        case BUFFER: {
            const unsigned from = handle(o), row = index_value(o.last());
            const uint64_t key = (uint64_t)from << 34 | (uint64_t)row << 2;
            auto had = blocks[now].made.find(key);
            unsigned line = had == blocks[now].made.end() ? 0 : had->second;
            if (!line) line = blocks[now].made[key] = call("cbufferLoadLegacy.i32", 59, type_ints, { from, row });
            return extract(line, p, want == WHOLE ? type_int : type_real);
        }
        case POINT: return call("outputControlPointID.i32", 107, type_int, {});
        case FORK_ROUND: case JOIN_ROUND: return call("gsInstanceID.i32", 100, type_int, {});
        case PLACE: return call("domainLocation.f32", 105, type_real, { whole(p) });
        case POINT_IN: case POINT_OUT: case CONSTANTS:
        case INPUT: {
            const OldOperand::Index &i = o.last();
            const unsigned axis = o.dims > 1 ? index_value(o.index[0]) : undefined(type_int); // 几何着色器：第几个顶点；曲面细分：第几个控制点
            if (i.relative < 0) return input(o.kind, i.base * 4 + p, axis);
            const Wide *w = range_of(i, o.kind);
            if (!w) break;
            const unsigned which = index_value(i);
            unsigned v = NONE;
            for (unsigned k = 0; k < w->count; k++) {
                if (!places_of(o.kind).count((w->first + k) * 4 + p)) continue;
                const unsigned one = as_whole(input(o.kind, (w->first + k) * 4 + p, axis));
                v = v == NONE ? one : choose(equal(which, whole(w->first + k)), one, v);
            }
            if (v != NONE) return v;
            break;
        }
        case OUTPUT: return read(OUTPUTS + o.index[0].base * 4 + p, now);
        case PRIMITIVE: return call("primitiveID.i32", 108, type_int, {});
        case THREAD: return call("threadId.i32", 93, type_int, { whole(p) });
        case GROUP: return call("groupId.i32", 94, type_int, { whole(p) });
        case THREAD_IN_GROUP: return call("threadIdInGroup.i32", 95, type_int, { whole(p) });
        case THREAD_INDEX: return call("flattenedThreadIdInGroup.i32", 96, type_int, {});
        case COVERAGE: return call("coverage.i32", 91, type_int, {});
        case GS_INSTANCE: return call("gsInstanceID.i32", 100, type_int, {});
        }
        missing("老字节码：读这种操作数（" + std::to_string(o.kind) + "）");
        return whole(0);
    }
    bool exact = false; // 这一条指令要不要照原样算
    unsigned source(const OldOperand &o, unsigned c, Want want)
    {
        unsigned v = as(raw_component(o, c, want), want);
        if (!o.negative && !o.absolute) return v;
        if (want == WHOLE) return make(2, 1, type_int, { whole(0), v }); // 整数的取负
        v = as_real(v);
        if (o.absolute) v = call("unary.f32", 6, type_real, { v }, exact);
        if (o.negative) v = make(2, 1, type_real, { real(0x80000000), v }, exact);
        return v;
    }

    // ---- 写 ----
    void store(const OldOperand &o, const unsigned (&values)[4], bool saturate)
    {
        if (o.kind == NOTHING) return;
        for (unsigned c = 0; c < 4; c++) {
            if (values[c] == NONE) continue;
            unsigned v = values[c];
            if (saturate) v = call("unary.f32", 7, type_real, { as_real(v) }, true);
            switch (o.kind) {
            case TEMP: write(o.index[0].base * 4 + c, v); break;
            case ARRAY: {
                const auto a = arrays.find(o.index[0].base);
                if (a == arrays.end() || c >= a->second.columns) break;
                v = as_whole(v);
                make(44, 0, NONE, { pointer(a->second.value, 0, plus(times(o.row == NONE ? index_value(o.index[1]) : o.row, a->second.columns), c)), v });
                break;
            }
            case OUTPUT: {
                const OldOperand::Index &i = o.last();
                if (i.relative < 0) {
                    write(OUTPUTS + i.base * 4 + c, v);
                    break;
                }
                const Wide *w = range_of(i, OUTPUT);
                if (!w) {
                    missing("老字节码：按下标写的输出没声明范围");
                    break;
                }
                const unsigned which = o.row == NONE ? index_value(i) : o.row;
                for (unsigned k = 0; k < w->count; k++) {
                    const unsigned place = OUTPUTS + (w->first + k) * 4 + c;
                    write(place, choose(equal(which, whole(w->first + k)), as_whole(v), as_whole(read(place, now))));
                }
                break;
            }
            default:
                if (special(o.kind)) write(SPECIALS + special(o.kind), v);
                else missing("老字节码：写这种操作数（" + std::to_string(o.kind) + "）");
            }
        }
    }
    static bool written(const OldOperand &o, unsigned c) { return o.kind != NOTHING && (o.count == 4 ? (o.mask >> c) & 1 : c == 0); }
    void outputs() // 把输出寄存器里现在的数交出去
    {
        const bool whole_patch = s.stage == STAGE_HULL && part; // 写的是整块面的数
        const std::vector<Element> &list = whole_patch ? s.constants : s.outputs;
        std::vector<std::vector<unsigned>> places(list.size());
        for (const auto &w : whole_patch ? constant_at : output_at) places[w.second.first].push_back(w.first);
        for (size_t k = 0; k < list.size(); k++) {
            const Element &e = list[k];
            const bool number = e.component_type == 9;
            if (e.start_row >= 256) places[k] = { NONE };
            for (size_t c = 0; c < places[k].size(); c++) {
                const unsigned v = read(places[k][c] == NONE ? SPECIALS + e.system_value : OUTPUTS + places[k][c], now);
                if (is_undefined(v) || (whole_patch && !own_constants.count(places[k][c]))) continue; // 没写过
                call(std::string(whole_patch ? "storePatchConstant" : "storeOutput") + (number ? ".f32" : ".i32"), whole_patch ? 106 : 5, NONE, { whole(e.id), whole(0), whole((uint32_t)c), number ? as_real(v) : as_whole(v) });
            }
        }
    }

    // ---- 指令 ----
    struct Frame {
        enum { IF, LOOP, SWITCH } kind;
        unsigned no = NONE, exit = NONE, header = NONE; // IF 的假那一支、汇合点；LOOP 的出口、头；SWITCH 的出口
        unsigned from = NONE, value = NONE;             // SWITCH 在哪一块、看哪个值
        std::vector<uint64_t> cases;                    // [默认块, 值, 块…]
        unsigned label = NONE;                          // 刚开的那一块：几个 case 挨着时是同一块
    };
    std::vector<Frame> frames;
    int offsets[3] = { 0, 0, 0 }; // 采样、读贴图带的偏移（写死在指令里）

    void leave() // ret
    {
        if (!writing()) return;
        if (s.stage != STAGE_GEOMETRY) outputs();
        Inst i;
        i.code = 10;
        blocks[now].insts.push_back(i), blocks[now].ended = true;
    }
    bool flow(unsigned op, uint32_t token, size_t p)
    {
        const bool nonzero = (token >> 18) & 1;
        auto condition = [&] {
            const OldOperand o = operand(p);
            if (!writing()) return truth(false);
            const unsigned v = as_truth(source(o, 0, ANY));
            return nonzero ? v : make(2, 12, type_bool, { v, truth(true) });
        };
        auto innermost = [&](bool loop) -> Frame * { // break 出循环或 switch，continue 只管循环
            for (size_t k = frames.size(); k-- > 0;)
                if (frames[k].kind == Frame::LOOP || (!loop && frames[k].kind == Frame::SWITCH)) return &frames[k];
            return nullptr;
        };
        switch (op) {
        case 31: { // if
            const unsigned c = condition();
            Frame f;
            f.kind = Frame::IF, f.no = new_block(), f.exit = new_block();
            const unsigned yes = new_block();
            branch(c, yes, f.no);
            frames.push_back(f), begin(yes);
            return true;
        }
        case 18: { // else
            if (frames.empty() || frames.back().kind != Frame::IF || frames.back().no == NONE) return m.fail("else 没有配对的 if");
            jump(frames.back().exit);
            begin(frames.back().no), frames.back().no = NONE;
            return true;
        }
        case 21: { // endif
            if (frames.empty() || frames.back().kind != Frame::IF) return m.fail("endif 没有配对的 if");
            const Frame f = frames.back();
            frames.pop_back();
            jump(f.exit);
            if (f.no != NONE) begin(f.no), jump(f.exit);
            begin(f.exit);
            return true;
        }
        case 48: { // loop
            Frame f;
            f.kind = Frame::LOOP, f.header = new_block(false), f.exit = new_block();
            jump(f.header);
            frames.push_back(f), begin(f.header);
            return true;
        }
        case 22: { // endloop
            if (frames.empty() || frames.back().kind != Frame::LOOP) return m.fail("endloop 没有配对的 loop");
            const Frame f = frames.back();
            frames.pop_back();
            jump(f.header), seal(f.header), begin(f.exit);
            return true;
        }
        case 2: case 3: case 7: case 8: { // break、breakc、continue、continuec
            const bool again = op == 7 || op == 8;
            const unsigned c = op == 3 || op == 8 ? condition() : NONE;
            const Frame *f = innermost(again);
            if (!f) return m.fail("break、continue 不在循环里");
            const unsigned to = again ? f->header : f->exit, next = new_block();
            if (c == NONE) jump(to);
            else branch(c, to, next);
            begin(next);
            return true;
        }
        case 76: { // switch
            const OldOperand o = operand(p);
            Frame f;
            f.kind = Frame::SWITCH, f.exit = new_block(), f.from = now, f.cases = { NONE };
            f.value = writing() ? as_whole(source(o, 0, ANY)) : whole(0);
            f.header = writing() ? 1 : 0; // 这个 switch 走得到
            if (f.header) { // 跳去哪几块等看完了所有的 case 再填
                Inst i;
                i.code = 12, i.args = { f.value };
                blocks[now].insts.push_back(i), blocks[now].ended = true;
            }
            frames.push_back(f), begin(new_block());
            return true;
        }
        case 6: case 10: { // case、default
            if (frames.empty() || frames.back().kind != Frame::SWITCH) return m.fail("case 不在 switch 里");
            Frame &f = frames.back();
            if (f.label == NONE || now != f.label || !blocks[now].insts.empty() || !blocks[now].now.empty()) { // 上一段没写 break 就接着往下走
                const unsigned b = new_block();
                jump(b);
                begin(b), f.label = b;
            }
            if (f.header) link(f.from, f.label);
            if (op == 10) f.cases[0] = f.label;
            else {
                const OldOperand o = operand(p);
                f.cases.push_back(whole(o.number[0])), f.cases.push_back(f.label);
            }
            return true;
        }
        case 23: { // endswitch
            if (frames.empty() || frames.back().kind != Frame::SWITCH) return m.fail("endswitch 没有配对的 switch");
            const Frame f = frames.back();
            frames.pop_back();
            jump(f.exit);
            if (f.header) {
                std::vector<uint64_t> &to = blocks[f.from].insts.back().extra;
                to = f.cases;
                if (to[0] == NONE) to[0] = f.exit, link(f.from, f.exit);
            }
            begin(f.exit);
            return true;
        }
        case 62: // ret
            leave();
            begin(new_block());
            return true;
        case 63: { // retc
            const unsigned c = condition(), yes = new_block(), next = new_block();
            branch(c, yes, next);
            begin(yes), leave(), begin(next);
            return true;
        }
        case 4: case 5: case 44: case 120: // call、callc、label、fcall
            missing("老字节码：子程序、接口（call、fcall）");
            return true;
        default: return false;
        }
    }

    // 每个分量各算各的
    template <typename One> void each(const OldOperand &to, bool saturate, One one)
    {
        unsigned v[4] = { NONE, NONE, NONE, NONE };
        for (unsigned c = 0; c < 4; c++)
            if (written(to, c)) v[c] = one(to.count == 4 ? c : 0);
        store(to, v, saturate);
    }
    unsigned unary(unsigned op, unsigned v, bool real_result = true) { return call(real_result ? "unary.f32" : "unaryBits.i32", op, real_result ? type_real : type_int, { v }, exact); }
    unsigned binary(unsigned op, unsigned a, unsigned b, bool numbers) { return call(numbers ? "binary.f32" : "binary.i32", op, numbers ? type_real : type_int, { a, b }, numbers); }
    unsigned bits(unsigned op, unsigned a, unsigned b) { return make(2, op, type_int, { a, b }); }

    unsigned undef_int() { return undefined(type_int); }
    // 贴图坐标：按形状放好，剩下的不给
    std::vector<unsigned> coordinates(const Resource &r, const OldOperand &from, Want want, unsigned most)
    {
        const unsigned n = r.shape == 1 || r.shape == 10 ? 1 : r.shape == 2 || r.shape == 6 || r.shape == 3 ? 2 : r.shape == 9 ? 4 : 3;
        std::vector<unsigned> list;
        for (unsigned c = 0; c < most; c++) list.push_back(c < n ? source(from, c, want) : undefined(want == REAL ? type_real : type_int));
        return list;
    }
    unsigned shift(unsigned d) { return offsets[d] ? whole((uint32_t)offsets[d]) : undef_int(); }
    void spill(const OldOperand &to, const OldOperand &from, unsigned got, unsigned type, bool saturate) // 结果按资源那个操作数的重排放
    {
        each(to, saturate, [&](unsigned c) { return extract(got, from.component(c), type); });
    }
    unsigned loaded_type(const Resource &r) const { return r.element == 4 || r.element == 5 ? type_int : type_real; }

    void sample(unsigned op, const OldOperand *o, bool saturate)
    {
        const OldOperand &to = o[0], &where = o[1];
        const bool programmed = op == 127 || op == 128; // gather4_po：偏移是算出来的
        const OldOperand &texture = o[programmed ? 3 : 2], &smp = o[programmed ? 4 : 3];
        const Resource *found = resource(texture);
        if (!found) return missing("老字节码：采样的资源没声明");
        const Resource r = *found;
        const unsigned type = loaded_type(r), several = type == type_int ? type_ints : type_reals;
        const std::string tail = type == type_int ? ".i32" : ".f32";
        std::vector<unsigned> a = { handle(texture), handle(smp) };
        std::vector<unsigned> place = coordinates(r, where, REAL, 4);
        unsigned shifted[2] = { shift(0), shift(1) };
        if (programmed) {
            uint32_t x, y;
            const unsigned ox = source(o[2], 0, WHOLE), oy = source(o[2], 1, WHOLE);
            if (is_number(ox, x) && is_number(oy, y) && (int32_t)x >= -8 && (int32_t)x < 8 && (int32_t)y >= -8 && (int32_t)y < 8) shifted[0] = ox, shifted[1] = oy;
            else { // Metal 的偏移只能是常量：折成坐标。只看低 6 位，带符号（规格的 gather4_po）
                const unsigned size = call("getDimensions", 72, type_ints, { a[0], whole(0) });
                for (unsigned d = 0; d < 2; d++) {
                    const unsigned step = make(3, 6, type_real, { bits(9, bits(7, d ? oy : ox, whole(26)), whole(26)) });
                    place[d] = make(2, 0, type_real, { place[d], make(2, 4, type_real, { step, make(3, 5, type_real, { extract(size, d, type_int) }) }) });
                }
            }
        }
        a.insert(a.end(), place.begin(), place.end());
        const unsigned none = undefined(type_real);
        const auto last = [&](unsigned k) { return source(o[k], 0, REAL); };
        unsigned got;
        switch (op) {
        case 108: // lod：x 是夹过的，y 是没夹过的
            each(to, saturate, [&](unsigned c) {
                const unsigned which = texture.component(c);
                if (which > 1) return real(0);
                return call("calculateLOD.f32", 81, type_real, { a[0], a[1], a[2], a[3], a[4], truth(which == 0) });
            });
            return;
        case 109: case 127: case 126: case 128: { // gather4、gather4_po、gather4_c、gather4_po_c：读哪个通道写在采样器上
            a.push_back(shifted[0]), a.push_back(shifted[1]), a.push_back(whole(smp.component(0)));
            const bool against = op == 126 || op == 128;
            if (against) a.push_back(last(programmed ? 5 : 4));
            got = call((against ? "textureGatherCmp" : "textureGather") + tail, against ? 74 : 73, several, a);
            break;
        }
        default:
            a.push_back(shift(0)), a.push_back(shift(1)), a.push_back(shift(2));
            switch (op) {
            case 69: a.push_back(none), got = call("sample" + tail, 60, several, a); break;
            case 70: a.push_back(last(4)), a.push_back(none), got = call("sampleCmp.f32", 64, several, a); break;
            case 71: a.push_back(last(4)), got = call("sampleCmpLevelZero.f32", 65, several, a); break;
            case 72: a.push_back(last(4)), got = call("sampleLevel" + tail, 62, several, a); break;
            case 74: a.push_back(last(4)), a.push_back(none), got = call("sampleBias" + tail, 61, several, a); break;
            default: // sample_d
                for (unsigned k = 4; k < 6; k++)
                    for (unsigned c = 0; c < 3; c++) a.push_back(source(o[k], c, REAL));
                a.push_back(none), got = call("sampleGrad" + tail, 63, several, a);
            }
        }
        spill(to, texture, got, type, saturate);
    }

    // 缓冲和组共享内存的一格：原始的给字节偏移，结构的给第几项、项里第几个字节
    unsigned shared_at(const OldOperand &g, unsigned first, unsigned second, unsigned word_)
    {
        const auto found = shared.find(g.index[0].base);
        if (found == shared.end()) {
            missing("老字节码：组共享内存没声明");
            return NONE;
        }
        const Shared one = found->second;
        unsigned at;
        if (one.stride) {
            uint32_t inner;
            at = times(first, one.stride / 4);
            at = is_number(second, inner) ? plus(at, inner / 4 + word_) : plus(sum(at, bits(8, second, whole(2))), word_);
        } else at = plus(bits(8, first, whole(2)), word_);
        return pointer(one.value, 3, at);
    }
    void load_buffer(const OldOperand &to, unsigned first, unsigned second, const OldOperand &from, bool saturate)
    {
        if (from.kind == SHARED) {
            each(to, saturate, [&](unsigned c) {
                const unsigned at = shared_at(from, first, second, from.component(c));
                return at == NONE ? whole(0) : make(20, 0, type_int, { at });
            });
            return;
        }
        spill(to, from, call("bufferLoad.i32", 68, type_ints, { handle(from), first, second }), type_int, saturate);
    }
    void store_buffer(const OldOperand &to, unsigned first, unsigned second, const OldOperand &value)
    {
        unsigned v[4];
        for (unsigned c = 0; c < 4; c++) v[c] = written(to, c) ? source(value, c, WHOLE) : undef_int();
        if (to.kind == SHARED) {
            for (unsigned c = 0; c < 4; c++) {
                if (!written(to, c)) continue;
                const unsigned at = shared_at(to, first, second, c);
                if (at != NONE) make(44, 0, NONE, { at, v[c] });
            }
            return;
        }
        call("bufferStore.i32", 69, NONE, { handle(to), first, second, v[0], v[1], v[2], v[3], whole(to.mask) });
    }
    // 原子。做法的号是 DXIL 的：0 加 1 与 2 或 3 异或 4 有符号小 5 有符号大 6 无符号小 7 无符号大 8 换；9 是比较交换
    void atomic(unsigned kind, const OldOperand *to, const OldOperand &target, const OldOperand &where, const OldOperand &value, const OldOperand *other)
    {
        unsigned got;
        if (target.kind == SHARED) {
            const auto g = shared.find(target.index[0].base);
            const bool structured = g != shared.end() && g->second.stride;
            const unsigned at = shared_at(target, source(where, 0, WHOLE), structured ? source(where, 1, WHOLE) : undef_int(), 0);
            if (at == NONE) return;
            if (kind == 9) {
                const unsigned pair = make(46, 0, compound(TypeKind::Struct, { type_int, type_bool }), { at, source(value, 0, WHOLE), source(*other, 0, WHOLE) });
                got = extract(pair, 0, type_int);
            } else {
                static const unsigned kinds[] = { 1, 3, 5, 6, 8, 7, 10, 9, 0 }; // LLVM 的 atomicrmw
                got = make(38, kinds[kind], type_int, { at, source(value, 0, WHOLE) });
            }
        } else {
            const Resource *r = resource(target);
            if (!r) return missing("老字节码：原子操作的资源没声明");
            std::vector<unsigned> a = { handle(target) };
            if (kind != 9) a.push_back(whole(kind));
            const unsigned n = r->shape == 11 || r->shape == 10 || r->shape == 1 ? 1 : r->shape == 12 || r->shape == 2 || r->shape == 6 ? 2 : 3;
            for (unsigned c = 0; c < 3; c++) a.push_back(c < n ? source(where, c, WHOLE) : undef_int());
            a.push_back(source(value, 0, WHOLE));
            if (kind == 9) a.push_back(source(*other, 0, WHOLE));
            got = call(kind == 9 ? "atomicCompareExchange.i32" : "atomicBinOp.i32", kind == 9 ? 79 : 78, type_int, a);
        }
        if (to) each(*to, false, [&](unsigned) { return got; });
    }

    bool operation(unsigned op, uint32_t token, size_t p, size_t end)
    {
        OldOperand o[8];
        unsigned n = 0;
        while (p < end && n < 8) o[n++] = operand(p);
        if (p != end) return m.fail("老字节码的指令 " + std::to_string(op) + " 长度对不上");
        const bool saturate = (token >> 13) & 1;
        const bool two = op == 38 || op == 77 || op == 78 || op == 81 || op == 132 || op == 133 || op == 142; // 两个目标的：imul、sincos、udiv、umul、uaddc、usubb、swapc
        for (unsigned k = 0; k < (two ? 2u : 1u) && k < n; k++)
            if ((o[k].kind == ARRAY || o[k].kind == OUTPUT) && o[k].last().relative >= 0) o[k].row = index_value(o[k].last());
        const OldOperand &to = o[0];
        const auto real_of = [&](unsigned k, unsigned c) { return source(o[k], c, REAL); };
        const auto whole_of = [&](unsigned k, unsigned c) { return source(o[k], c, WHOLE); };
        const auto need = [&](unsigned least) { return n >= least || m.fail("老字节码的指令 " + std::to_string(op) + " 操作数不够"); };
        const auto reals = [&](unsigned code) { // 小数的四则
            each(to, saturate, [&](unsigned c) { return make(2, code, type_real, { real_of(1, c), real_of(2, c) }, exact); });
            return true;
        };
        const auto wholes = [&](unsigned code) { // 整数的四则、位运算
            each(to, false, [&](unsigned c) { return bits(code, whole_of(1, c), whole_of(2, c)); });
            return true;
        };
        const auto compares = [&](unsigned predicate, bool numbers) { // 答全 1 或 0。小数的有 NaN 就照规矩算，不管让不让换次序
            each(to, false, [&](unsigned c) {
                return spread(make(28, predicate, type_bool, { source(o[1], c, numbers ? REAL : WHOLE), source(o[2], c, numbers ? REAL : WHOLE) }, numbers));
            });
            return true;
        };
        const auto units = [&](unsigned code) {
            each(to, saturate, [&](unsigned c) { return unary(code, real_of(1, c)); });
            return true;
        };
        const auto counts = [&](unsigned code) {
            each(to, false, [&](unsigned c) { return unary(code, whole_of(1, c), false); });
            return true;
        };
        const auto dots = [&](unsigned width) {
            std::vector<unsigned> a;
            for (unsigned k = 1; k < 3; k++)
                for (unsigned c = 0; c < width; c++) a.push_back(real_of(k, c));
            const unsigned v = call("dot.f32", 52 + width, type_real, a, exact);
            each(to, saturate, [&](unsigned) { return v; });
            return true;
        };
        const auto logic = [&](unsigned code) { // 与、或：两边都是比较的结果就按真假算，后面的分支、选择用得上
            each(to, false, [&](unsigned c) {
                const unsigned a = whole_of(1, c), b = whole_of(2, c);
                const auto x = truths.find(a), y = truths.find(b);
                if (x != truths.end() && y != truths.end()) return spread(make(2, code, type_bool, { x->second, y->second }));
                return bits(code, a, b);
            });
            return true;
        };
        switch (op) {
        case 0: return need(3) && reals(0);
        case 56: return need(3) && reals(2);
        case 14: return need(3) && reals(4);
        case 15: return need(3) && dots(2);
        case 16: return need(3) && dots(3);
        case 17: return need(3) && dots(4);
        case 50: // mad
            if (!need(4)) return false;
            each(to, saturate, [&](unsigned c) { return call("tertiary.f32", 46, type_real, { real_of(1, c), real_of(2, c), real_of(3, c) }, exact); });
            return true;
        case 51: case 52: // min、max
            if (!need(3)) return false;
            each(to, saturate, [&](unsigned c) { return binary(op == 52 ? 35 : 36, real_of(1, c), real_of(2, c), true); });
            return true;
        case 24: return need(3) && compares(1, true);   // eq
        case 57: return need(3) && compares(14, true);  // ne：有 NaN 是真
        case 49: return need(3) && compares(4, true);   // lt
        case 29: return need(3) && compares(3, true);   // ge
        case 32: return need(3) && compares(32, false); // ieq
        case 39: return need(3) && compares(33, false); // ine
        case 34: return need(3) && compares(40, false); // ilt
        case 33: return need(3) && compares(39, false); // ige
        case 79: return need(3) && compares(36, false); // ult
        case 80: return need(3) && compares(35, false); // uge
        case 25: return need(2) && units(21); // exp
        case 47: return need(2) && units(23); // log
        case 26: return need(2) && units(22); // frc
        case 64: return need(2) && units(26); // round_ne
        case 65: return need(2) && units(27); // round_ni
        case 66: return need(2) && units(28); // round_pi
        case 67: return need(2) && units(29); // round_z
        case 68: return need(2) && units(25); // rsq
        case 75: return need(2) && units(24); // sqrt
        case 129: // rcp
            if (!need(2)) return false;
            each(to, saturate, [&](unsigned c) { return make(2, 4, type_real, { real(0x3f800000), real_of(1, c) }, exact); });
            return true;
        case 77: { // sincos：头一个是正弦，第二个是余弦
            if (!need(3)) return false;
            unsigned angle[4];
            for (unsigned c = 0; c < 4; c++) angle[c] = written(o[0], c) || written(o[1], c) ? real_of(2, c) : NONE;
            each(o[0], saturate, [&](unsigned c) { return unary(13, angle[c]); });
            each(o[1], saturate, [&](unsigned c) { return unary(12, angle[c]); });
            return true;
        }
        case 54: // mov：照位搬
            if (!need(2)) return false;
            each(to, saturate, [&](unsigned c) { return source(o[1], c, ANY); });
            return true;
        case 55: // movc
            if (!need(4)) return false;
            each(to, saturate, [&](unsigned c) {
                const unsigned test = as_truth(source(o[1], c, ANY));
                unsigned a = source(o[2], c, ANY), b = source(o[3], c, ANY);
                if (m.type_of(a) == type_real || m.type_of(b) == type_real) a = as_real(a), b = as_real(b);
                return choose(test, a, b);
            });
            return true;
        case 142: { // swapc
            if (!need(5)) return false;
            unsigned a[4] = { NONE, NONE, NONE, NONE }, b[4] = { NONE, NONE, NONE, NONE };
            for (unsigned c = 0; c < 4; c++) {
                if (!written(o[0], c) && !written(o[1], c)) continue;
                const unsigned test = as_truth(source(o[2], c, ANY)), x = as_whole(source(o[3], c, ANY)), y = as_whole(source(o[4], c, ANY));
                if (written(o[0], c)) a[c] = choose(test, y, x);
                if (written(o[1], c)) b[c] = choose(test, x, y);
            }
            store(o[0], a, saturate), store(o[1], b, saturate);
            return true;
        }
        case 30: return need(3) && wholes(0);  // iadd
        case 41: return need(3) && wholes(7);  // ishl
        case 42: return need(3) && wholes(9);  // ishr
        case 85: return need(3) && wholes(8);  // ushr
        case 1: return need(3) && logic(10);   // and
        case 60: return need(3) && logic(11);  // or
        case 87: return need(3) && wholes(12); // xor
        case 59: // not
            if (!need(2)) return false;
            each(to, false, [&](unsigned c) {
                const unsigned v = whole_of(1, c);
                const auto known = truths.find(v);
                return known != truths.end() ? spread(make(2, 12, type_bool, { known->second, truth(true) })) : bits(12, v, whole(0xffffffff));
            });
            return true;
        case 40: // ineg
            if (!need(2)) return false;
            each(to, false, [&](unsigned c) { return bits(1, whole(0), whole_of(1, c)); });
            return true;
        case 36: case 37: case 83: case 84: { // imax、imin、umax、umin
            if (!need(3)) return false;
            const unsigned kind = op == 36 ? 37 : op == 37 ? 38 : op == 83 ? 39 : 40;
            each(to, false, [&](unsigned c) { return binary(kind, whole_of(1, c), whole_of(2, c), false); });
            return true;
        }
        case 35: case 82: // imad、umad
            if (!need(4)) return false;
            each(to, false, [&](unsigned c) { return call("tertiary.i32", op == 35 ? 48 : 49, type_int, { whole_of(1, c), whole_of(2, c), whole_of(3, c) }); });
            return true;
        case 38: case 81: { // imul、umul：高 32 位、低 32 位
            if (!need(4)) return false;
            unsigned high[4] = { NONE, NONE, NONE, NONE }, low[4] = { NONE, NONE, NONE, NONE };
            for (unsigned c = 0; c < 4; c++) {
                if (!written(o[0], c) && !written(o[1], c)) continue;
                const unsigned a = whole_of(2, c), b = whole_of(3, c);
                if (written(o[1], c)) low[c] = bits(2, a, b);
                if (!written(o[0], c)) continue;
                const unsigned widen = op == 38 ? 2 : 1, both = make(2, 2, type_long, { make(3, widen, type_long, { a }), make(3, widen, type_long, { b }) });
                high[c] = make(3, 0, type_int, { make(2, 8, type_long, { both, constant(type_long, Constant::Int, 32) }) });
            }
            store(o[0], high, false), store(o[1], low, false);
            return true;
        }
        case 78: { // udiv：商、余数
            if (!need(4)) return false;
            unsigned whole_part[4] = { NONE, NONE, NONE, NONE }, rest[4] = { NONE, NONE, NONE, NONE };
            for (unsigned c = 0; c < 4; c++) {
                if (!written(o[0], c) && !written(o[1], c)) continue;
                const unsigned a = whole_of(2, c), b = whole_of(3, c);
                if (written(o[0], c)) whole_part[c] = bits(3, a, b);
                if (written(o[1], c)) rest[c] = bits(5, a, b);
            }
            store(o[0], whole_part, false), store(o[1], rest, false);
            return true;
        }
        case 132: case 133: { // uaddc、usubb：结果、进位（借位）是 1 或 0
            if (!need(4)) return false;
            unsigned v[4] = { NONE, NONE, NONE, NONE }, carry[4] = { NONE, NONE, NONE, NONE };
            const unsigned pair = compound(TypeKind::Struct, { type_int, type_bool });
            for (unsigned c = 0; c < 4; c++) {
                if (!written(o[0], c) && !written(o[1], c)) continue;
                const unsigned got = call("binaryWithCarryOrBorrow.i32", op == 132 ? 44 : 45, pair, { whole_of(2, c), whole_of(3, c) });
                if (written(o[0], c)) v[c] = extract(got, 0, type_int);
                if (written(o[1], c)) carry[c] = make(3, 1, type_int, { extract(got, 1, type_bool) });
            }
            store(o[0], v, false), store(o[1], carry, false);
            return true;
        }
        case 27: case 28: // ftoi、ftou
            if (!need(2)) return false;
            each(to, false, [&](unsigned c) { return make(3, op == 27 ? 4 : 3, type_int, { real_of(1, c) }); });
            return true;
        case 43: case 86: // itof、utof
            if (!need(2)) return false;
            each(to, saturate, [&](unsigned c) { return make(3, op == 43 ? 6 : 5, type_real, { whole_of(1, c) }); });
            return true;
        case 130: // f32tof16
            if (!need(2)) return false;
            each(to, false, [&](unsigned c) { return call("legacyF32ToF16", 130, type_int, { real_of(1, c) }); });
            return true;
        case 131: // f16tof32
            if (!need(2)) return false;
            each(to, saturate, [&](unsigned c) { return call("legacyF16ToF32", 131, type_real, { whole_of(1, c) }); });
            return true;
        case 134: return need(2) && counts(31); // countbits
        case 135: return need(2) && counts(33); // firstbit_hi
        case 136: return need(2) && counts(32); // firstbit_lo
        case 137: return need(2) && counts(34); // firstbit_shi
        case 141: return need(2) && counts(30); // bfrev
        case 138: case 139: // ubfe、ibfe（宽、从哪一位起、值）：宽是 0 答 0；到头了的只右移
            if (!need(4)) return false;
            each(to, false, [&](unsigned c) {
                const unsigned right = op == 138 ? 8 : 9, wide = bits(10, whole_of(1, c), whole(31)), from = bits(10, whole_of(2, c), whole(31)), v = whole_of(3, c);
                const unsigned reach = sum(wide, from), inside = bits(right, bits(7, v, bits(1, whole(32), reach)), bits(1, whole(32), wide));
                return choose(equal(wide, whole(0)), whole(0), choose(make(28, 36, type_bool, { reach, whole(32) }), inside, bits(right, v, from)));
            });
            return true;
        case 140: // bfi（宽、从哪一位起、塞进去的、底子）
            if (!need(5)) return false;
            each(to, false, [&](unsigned c) {
                const unsigned from = bits(10, whole_of(2, c), whole(31)), ones = bits(1, bits(7, whole(1), bits(10, whole_of(1, c), whole(31))), whole(1)), mask = bits(7, ones, from);
                return bits(11, bits(10, bits(7, whole_of(3, c), from), mask), bits(10, whole_of(4, c), bits(12, mask, whole(0xffffffff))));
            });
            return true;
        case 213: // msad（参考、源、累加）
            if (!need(4)) return false;
            each(to, false, [&](unsigned c) { return call("msad.i32", 50, type_int, { whole_of(1, c), whole_of(2, c), whole_of(3, c) }); });
            return true;
        case 11: case 122: case 12: case 124: case 123: case 125: { // deriv_rtx、deriv_rty：没说粗细的按粗的
            if (!need(2)) return false;
            const unsigned kind = op == 11 || op == 122 ? 83 : op == 12 || op == 124 ? 84 : op == 123 ? 85 : 86;
            each(to, saturate, [&](unsigned c) { return unary(kind, real_of(1, c)); });
            return true;
        }
        case 13: { // discard
            if (!need(1)) return false;
            const unsigned v = as_truth(source(o[0], 0, ANY));
            call("discard", 82, NONE, { (token >> 18) & 1 ? v : make(2, 12, type_bool, { v, truth(true) }) });
            return true;
        }
        case 45: case 46: case 163: { // ld、ld2dms、ld_uav_typed：坐标是整数，w 是第几级
            if (!need(3)) return false;
            const Resource *found = resource(o[2]);
            if (!found) return missing("老字节码：读的资源没声明"), true;
            const Resource r = *found;
            const unsigned type = loaded_type(r), several = type == type_int ? type_ints : type_reals, from = handle(o[2]);
            const std::string tail = type == type_int ? ".i32" : ".f32";
            if (r.shape == 10) return spill(to, o[2], call("bufferLoad" + tail, 68, several, { from, whole_of(1, 0), undef_int() }), type, saturate), true;
            const unsigned level = op == 46 ? (need(4) ? whole_of(3, 0) : NONE) : op == 45 ? whole_of(1, 3) : undef_int();
            if (level == NONE) return false;
            std::vector<unsigned> a = { from, level };
            for (unsigned v : coordinates(r, o[1], WHOLE, 3)) a.push_back(v);
            for (unsigned d = 0; d < 3; d++) a.push_back(shift(d));
            return spill(to, o[2], call("textureLoad" + tail, 66, several, a), type, saturate), true;
        }
        case 164: { // store_uav_typed
            if (!need(3)) return false;
            const Resource *found = resource(o[0]);
            if (!found) return missing("老字节码：写的资源没声明"), true;
            const Resource r = *found;
            const bool integers = loaded_type(r) == type_int;
            std::vector<unsigned> a = { handle(o[0]) };
            for (unsigned v : coordinates(r, o[1], WHOLE, r.shape == 10 ? 2 : 3)) a.push_back(v);
            for (unsigned c = 0; c < 4; c++) a.push_back(source(o[2], c, integers ? WHOLE : REAL));
            a.push_back(whole(15));
            call(std::string(r.shape == 10 ? "bufferStore" : "textureStore") + (integers ? ".i32" : ".f32"), r.shape == 10 ? 69 : 67, NONE, a);
            return true;
        }
        case 165: return need(3) && (load_buffer(to, whole_of(1, 0), undef_int(), o[2], saturate), true);           // ld_raw
        case 167: return need(4) && (load_buffer(to, whole_of(1, 0), whole_of(2, 0), o[3], saturate), true);        // ld_structured
        case 166: return need(3) && (store_buffer(to, whole_of(1, 0), undef_int(), o[2]), true);                    // store_raw
        case 168: return need(4) && (store_buffer(to, whole_of(1, 0), whole_of(2, 0), o[3]), true);                 // store_structured
        case 69: case 70: case 71: case 72: case 73: case 74: case 108: case 109: case 126: case 127: case 128: {
            static const std::map<unsigned, unsigned> least = { { 69, 4 }, { 70, 5 }, { 71, 5 }, { 72, 5 }, { 73, 6 }, { 74, 5 }, { 108, 4 }, { 109, 4 }, { 126, 5 }, { 127, 5 }, { 128, 6 } };
            return need(least.at(op)) && (sample(op, o, saturate), true);
        }
        case 61: { // resinfo（第几级、资源）：第 11 位起是答成什么：0 小数、1 尺寸的倒数、2 整数
            if (!need(3)) return false;
            const Resource *r = resource(o[2]);
            if (!r) return missing("老字节码：问大小的资源没声明"), true;
            const unsigned how = (token >> 11) & 3, sizes = r->shape == 1 || r->shape == 6 ? 1 : r->shape == 4 ? 3 : 2;
            const bool one_level = r->shape == 3 || r->shape == 8 || r->cls == CLASS_UAV;
            const unsigned got = call("getDimensions", 72, type_ints, { handle(o[2]), one_level ? undef_int() : whole_of(1, 0) });
            each(to, saturate, [&](unsigned c) {
                const unsigned which = o[2].component(c), v = one_level && which == 3 ? whole(1) : extract(got, which, type_int);
                if (how == 2) return v;
                const unsigned number = make(3, 5, type_real, { v });
                return how == 1 && which < sizes ? make(2, 4, type_real, { real(0x3f800000), number }, exact) : number;
            });
            return true;
        }
        case 121: { // bufinfo：元素个数（原始的是字节数）
            if (!need(2)) return false;
            const Resource *r = resource(o[1]);
            if (!r) return missing("老字节码：问大小的资源没声明"), true;
            const unsigned got = call("getDimensions", 72, type_ints, { handle(o[1]), undef_int() }), stride = r->shape == 12 ? r->stride : 0;
            each(to, false, [&](unsigned c) { return o[1].component(c) == 0 ? extract(got, 0, type_int) : whole(o[1].component(c) == 1 ? stride : 0); });
            return true;
        }
        case 111: { // sampleinfo：几个采样点；第 11 位是答整数
            if (!need(2)) return false;
            const unsigned count = o[1].kind == RASTERIZER ? call("renderTargetGetSampleCount", 77, type_int, {})
                                                           : extract(call("getDimensions", 72, type_ints, { handle(o[1]), undef_int() }), 3, type_int);
            const bool integers = (token >> 11) & 1;
            each(to, false, [&](unsigned c) { return o[1].component(c) ? whole(0) : integers ? count : make(3, 5, type_real, { count }); });
            return true;
        }
        case 110: { // samplepos
            if (!need(3)) return false;
            const unsigned pair = compound(TypeKind::Struct, { type_real, type_real });
            const unsigned got = o[1].kind == RASTERIZER ? call("renderTargetGetSamplePosition", 76, pair, { whole_of(2, 0) })
                                                         : call("texture2DMSGetSamplePosition", 75, pair, { handle(o[1]), whole_of(2, 0) });
            each(to, false, [&](unsigned c) { return o[1].component(c) < 2 ? extract(got, o[1].component(c), type_real) : real(0); });
            return true;
        }
        case 203: case 204: case 205: { // eval_snapped、eval_sample_index、eval_centroid
            if (!need(op == 205 ? 2 : 3)) return false;
            if (o[1].kind != INPUT || o[1].dims != 1) return m.fail("老字节码：算插值的不是输入");
            std::vector<unsigned> where; // 在哪儿算
            if (op != 205) where.push_back(whole_of(2, 0));
            if (op == 203) where.push_back(whole_of(2, 1));
            const auto one = [&](unsigned place) {
                const auto e = input_at.find(place);
                const auto flat = input_mode.find(place);
                if (e == input_at.end() || s.inputs[e->second.first].component_type != 9 || (flat != input_mode.end() && flat->second == 1)) return input(INPUT, place, undefined(type_int));
                std::vector<unsigned> a = { whole(s.inputs[e->second.first].id), whole(0), whole(e->second.second) };
                a.insert(a.end(), where.begin(), where.end());
                return call(op == 203 ? "evalSnapped.f32" : op == 204 ? "evalSampleIndex.f32" : "evalCentroid.f32", op == 203 ? 87 : op == 204 ? 88 : 89, type_real, a);
            };
            const OldOperand::Index &i = o[1].last();
            const Wide *w = i.relative < 0 ? nullptr : range_of(i, INPUT);
            if (i.relative >= 0 && !w) return m.fail("老字节码：按下标读的输入没声明范围");
            const unsigned which = w ? index_value(i) : NONE;
            each(to, saturate, [&](unsigned c) {
                const unsigned p = o[1].component(c);
                if (!w) return one(i.base * 4 + p);
                unsigned v = NONE;
                for (unsigned k = 0; k < w->count; k++) {
                    if (!input_at.count((w->first + k) * 4 + p)) continue;
                    const unsigned got = as_whole(one((w->first + k) * 4 + p));
                    v = v == NONE ? got : choose(equal(which, whole(w->first + k)), got, v);
                }
                return v == NONE ? whole(0) : v;
            });
            return true;
        }
        case 178: case 179: { // imm_atomic_alloc、imm_atomic_consume
            if (!need(2)) return false;
            const unsigned got = call("bufferUpdateCounter", 70, type_int, { handle(o[1]), whole(op == 178 ? 1 : 0xffffffff) });
            each(to, false, [&](unsigned) { return got; });
            return true;
        }
        case 169: case 170: case 171: case 173: case 174: case 175: case 176: case 177: { // atomic_*：不要原值
            static const unsigned kinds[] = { 1, 2, 3, 9, 0, 5, 4, 7, 6 };
            return need(3) && (atomic(kinds[op - 169], nullptr, o[0], o[1], o[2], nullptr), true);
        }
        case 172: return need(4) && (atomic(9, nullptr, o[0], o[1], o[2], &o[3]), true); // atomic_cmp_store
        case 180: case 181: case 182: case 183: case 184: case 186: case 187: case 188: case 189: { // imm_atomic_*
            static const unsigned kinds[] = { 0, 1, 2, 3, 8, 9, 5, 4, 7, 6 };
            return need(4) && (atomic(kinds[op - 180], &o[0], o[1], o[2], o[3], nullptr), true);
        }
        case 185: return need(5) && (atomic(9, &o[0], o[1], o[2], o[3], &o[4]), true);
        case 190: { // sync：第 11 位等齐、12 组共享、13 组内的可读写、14 全局的可读写
            const unsigned f = (token >> 11) & 15;
            call("barrier", 80, NONE, { whole((f & 1) | (f & 2 ? 8 : 0) | (f & 4) | (f & 8 ? 2 : 0)) });
            return true;
        }
        case 19: case 117: case 9: case 118: case 20: case 119: { // emit、cut、emit_then_cut，带不带第几路
            if (n && o[0].kind == STREAM && o[0].index[0].base) missing("几何着色器往第 0 路以外的流输出");
            const bool cuts = op != 19 && op != 117;
            if (op != 9 && op != 118) outputs(), call("emitStream", 97, NONE, { whole(0) });
            if (cuts) call("cutStream", 98, NONE, { whole(0) });
            return true;
        }
        default: break;
        }
        missing("老字节码的指令 " + std::to_string(op));
        return true;
    }

    // ---- 整个程序 ----
    bool program()
    {
        common_types();
        begin(new_block());
        at = 2;
        const size_t length = std::min<size_t>(word(1), words);
        // 外壳着色器分几段：共用的声明，一个控制点跑一遍的（没有就是原样抄过去），几个给整块面算数的（fork、join，照先后）。只读共用的声明和要的那一段
        bool wanted = true;
        if (s.stage == STAGE_HULL) s.parts = 1, s.copies = true;
        while (at < length && m.error.empty()) {
            const uint32_t token = word(at);
            const unsigned op = token & 0x7ff;
            const size_t size = op == 53 ? word(at + 1) : (token >> 24) & 127, end = at + size;
            if (!size || end > length) return m.fail("老字节码的指令长度不对");
            if (s.stage == STAGE_HULL && op >= 114 && op <= 116) {
                if (op == 114) wanted = !part, s.copies = false;
                else wanted = part == s.parts++;
                // 一段从头翻一遍。整块面的数一共 32 行 4 列，正经的到不了这么多段；一个字一段的坏码流能有几十万段
                if (s.parts > 256) return m.fail("老字节码：外壳着色器分的段太多");
                at = end;
                continue;
            }
            if (!wanted) {
                at = end;
                continue;
            }
            size_t p = at + (op == 53 ? 2 : 1);
            offsets[0] = offsets[1] = offsets[2] = 0;
            for (bool more = op != 53 && token >> 31; more && p < end; p++) { // 扩展字：低 6 位是 1 的是采样偏移，第 9 位起一个 4 位，带符号
                const uint32_t e = word(p);
                if ((e & 63) == 1)
                    for (unsigned d = 0; d < 3; d++) offsets[d] = (int)(e << (19 - 4 * d)) >> 28;
                more = e >> 31;
            }
            nested.clear();
            exact = strict || ((token >> 19) & 15);
            if (declaration(op, token, p, end) || flow(op, token, p)) {
            } else if (m.error.empty() && writing() && !operation(op, token, p, end)) return m.fail("老字节码的指令 " + std::to_string(op) + " 不对");
            at = end;
        }
        if (!m.error.empty()) return false;
        if (!frames.empty()) return m.fail("老字节码的分支、循环没有收尾");
        leave();
        return finish();
    }
    // 读完了才知道的：像素着色器每个输入怎么插值（没用到的不会声明，整数的总是不插值）；几何着色器的图元号不从输入里来
    void settle_inputs()
    {
        for (const auto &one : input_mode) {
            const auto e = input_at.find(one.first);
            if (e != input_at.end()) s.inputs[e->second.first].interpolation = one.second;
        }
        for (Element &e : s.inputs)
            if (!e.interpolation) e.interpolation = e.component_type == 9 ? 2 : 1;
        s.inputs.erase(std::remove_if(s.inputs.begin(), s.inputs.end(), [](const Element &e) { return e.start_row == 0xffffffff; }), s.inputs.end());
    }
    // PHI 里能省的省掉，没人用的算式扔掉，块和值排好号
    bool finish()
    {
        std::vector<unsigned> number(blocks.size(), NONE), kept;
        for (unsigned b : order)
            if (alive(b) && blocks[b].ended) number[b] = (unsigned)kept.size(), kept.push_back(b);
        for (bool again = true; again;) {
            again = false;
            for (unsigned b : kept)
                for (Inst &phi : blocks[b].phis) {
                    if (forward.count(phi.value)) continue;
                    unsigned only = NONE;
                    bool several = false;
                    for (unsigned a : phi.args) {
                        a = settled(a);
                        if (a == phi.value || a == only) continue;
                        several |= only != NONE, only = a;
                    }
                    if (several) continue;
                    forward[phi.value] = only == NONE ? undefined(type_int) : only;
                    again = true;
                }
        }
        std::unordered_map<unsigned, Inst *> maker;
        std::vector<Inst *> todo;
        const auto has_effect = [&](const Inst &i) {
            if (i.code == 10 || i.code == 11 || i.code == 12 || i.code == 44 || i.code == 38 || i.code == 46) return true;
            if (i.code != 34) return false;
            const Constant *c = m.constant(i.args[0]);
            const uint64_t op = c ? c->bits : 0;
            return op == 5 || op == 106 || op == 67 || op == 69 || op == 70 || op == 78 || op == 79 || op == 80 || op == 82 || op == 97 || op == 98;
        };
        for (unsigned b : kept)
            for (std::vector<Inst> *list : { &blocks[b].phis, &blocks[b].insts })
                for (Inst &i : *list) {
                    for (unsigned &a : i.args) a = settled(a);
                    if (i.value != NONE) maker[i.value] = &i;
                    if (has_effect(i)) todo.push_back(&i);
                }
        std::unordered_set<const Inst *> used(todo.begin(), todo.end());
        while (!todo.empty()) {
            const Inst *i = todo.back();
            todo.pop_back();
            for (unsigned a : i->args) {
                auto from = maker.find(a);
                if (from != maker.end() && used.insert(from->second).second) todo.push_back(from->second);
            }
        }
        for (unsigned b : kept)
            for (std::vector<Inst> *list : { &blocks[b].phis, &blocks[b].insts })
                for (Inst &i : *list) {
                    if (!used.count(&i) || forward.count(i.value)) continue;
                    if (i.code == 11 || i.code == 16)
                        for (uint64_t &to : i.extra) to = number[(size_t)to];
                    if (i.code == 12)
                        for (size_t k = 0; k < i.extra.size(); k += 2) i.extra[k] = number[(size_t)i.extra[k]];
                    if (i.value != NONE) m.values[i.value].index = (unsigned)m.body.size();
                    m.body.push_back(i);
                }
        m.blocks = (unsigned)kept.size(), m.body_function = 0;
        return m.error.empty();
    }
};
