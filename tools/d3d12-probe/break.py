#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""故意弄坏我们的代码，看测试抓不抓得到：tools/d3d12-probe/break.py [要弄坏的名字里有的字]；break.py --find 只看要弄坏的那些句子还在不在

一处一份拷贝，改坏一句，编、跑；报错才算抓到。CASES 用小测试（native.mm）抓，WHOLE 用整套比对（mac.sh）抓，BYTES 用坏输入（bytes.sh）抓，FLOW 用随机流程（tools/shader-corpus/flow.sh）抓。全抓到（或者写明了为什么抓不到）答 0。
只弄坏数值和选择，不弄坏围栏、屏障、先后，也不弄坏「描述符从哪一格起」：那会让显卡卡死，连累整台机器（手册「流程」）。
改了 gpu.mm 里下面引的那几句，这里会说「找不到」，照着改过来；新做的功能往 CASES 里加几处。
"""
import concurrent.futures, os, shutil, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
SOURCE = os.path.join(HERE, "../../base/d3d12")
MAC, STORE, TRANSLATOR, OLD, WINDOWS = "unix/gpu.mm", "unix/store.h", "dxil/dxil.cpp", "dxil/shex.h", "pe/d3d12.cpp"
# 名字、哪个文件、原来的那句、改坏的那句、抓不到是为什么（没有就是必须抓到）
CASES = [
    ('分不分出去编：来回不留一截', MAC, '(behind ? 0.8 : 0.9)', '0.9', None),
    ('分不分出去编：分出去以后也重新量', MAC, 'if (timed * 2 > bytes) each =', 'each =', None),
    ('登记表：不看是哪一种', MAC, 'if (at != alive.end() && at->second.kind == kind) {', 'if (at != alive.end()) {', None),
    ('登记表：视图的单子不答', MAC, 'if (views) *views = at->second.views;', '', None),
    ('着色语言版本：报低了不退', MAC, 'if (library || version >= 31) return library;', 'return library;', None),
    ('矩形：没看是第几级的大小', MAC,
     'wide = (int32_t)MAX(w.texture.width >> w.mip, (NSUInteger)1), high',
     'wide = (int32_t)MAX(w.texture.width, (NSUInteger)1), high',
     '出界的矩形 Metal 自己也裁，结果一样；留着是因为文档不许剪裁框出界'),
    ('矩形：只清头一层', MAC,
     '        for (uint32_t l = 0; l < w.layers; l++) {\n            MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];\n            auto keep',
     '        for (uint32_t l = 0; l < 1; l++) {\n            MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];\n            auto keep',
     None),
    ('矩形：反着的也当真的', MAC,
     'if (left >= right || top >= bottom) continue;',
     'if (left == right || top >= bottom) continue;',
     '宽成了很大的数，Metal 裁完是空的，结果一样；留着的道理同上'),
    ('矩形：只清头一块', MAC,
     'for (const MTLScissorRect &part : parts) {',
     'for (const MTLScissorRect &part : { parts[0] }) {',
     None),
    ('矩形：只清模板时把深度也写了', MAC,
     'flat_depth(w.flags & 1, stencil && (w.flags & 2))',
     'flat_depth(true, stencil && (w.flags & 2))',
     None),
    ('矩形：没把记着的整张清屏先做掉', MAC,
     '        end_compute();\n        rinse();\n        const struct { float rgba[4]; }',
     '        end_compute();\n        const struct { float rgba[4]; }',
     None),
    ('矩形：整数格式当小数写', MAC,
     'case MTLPixelFormatRGB10A2Uint: case MTLPixelFormatRG32Uint: case MTLPixelFormatRGBA16Uint: case MTLPixelFormatRGBA32Uint: return 1;',
     'case MTLPixelFormatRGB10A2Uint: case MTLPixelFormatRG32Uint: case MTLPixelFormatRGBA16Uint: case MTLPixelFormatRGBA32Uint: return 0;',
     None),
    ('分面：模板当深度拷', MAC,
     'return plane == KGPU_PLANE_STENCIL ? MTLBlitOptionStencilFromDepthStencil : MTLBlitOptionDepthFromDepthStencil;',
     'return MTLBlitOptionDepthFromDepthStencil;',
     None),
    ('分面：两边互拷时两面一起', MAC,
     'if ((has_stencil(from.pixelFormat) && copy->from_plane) || (has_stencil(to.pixelFormat) && copy->to_plane)) {',
     'if (from.pixelFormat != to.pixelFormat && ((has_stencil(from.pixelFormat) && copy->from_plane) || (has_stencil(to.pixelFormat) && copy->to_plane))) {',
     None),
    ('类型缓冲的视图：换个位置就另建一个', MAC,
     'one.dxgi == dxgi && one.write == write && one.window == window',
     'one.dxgi == dxgi && one.write == write && one.window == window && one.view.buffer.length == offset',
     None),
    ('类型缓冲的视图：缓冲放掉时不管', MAC,
     'for (const TypedView &one : made) not_resident(one.view);',
     '',
     None),
    ('条件：反了', MAC,
     'skipping = p->skip_when_not_zero ? value != 0 : value == 0;',
     'skipping = p->skip_when_not_zero ? value == 0 : value != 0;',
     None),
    ('条件：关掉以后还在跳过', MAC,
     '                r.skipping = false;\n                if (!p->buffer) break;',
     '                if (!p->buffer) break;',
     None),
    ('条件：没等显卡写完就看', MAC,
     '                if (!wait_done(args->ticket)) {\n                    args->hung = 1;',
     '                if (false) {\n                    args->hung = 1;',
     None),
    ('条件：下一段接不上前一段设的', MAC,
     'submit_part(args, at, end, recorder.get(), nullptr);',
     'submit_part(args, at, end, nullptr, nullptr);',
     None),
    ('条件：只跳过画、不跳过清', MAC,
     '    case KGPU_OP_CLEAR_COLOR:\n    case KGPU_OP_CLEAR_DEPTH:\n    case KGPU_OP_CLEAR_VIEW:\n    case KGPU_OP_RESOLVE: return true;',
     '    case KGPU_OP_RESOLVE: return true;',
     None),
    ('掩码：没给着色器', MAC,
     'options.masked = masked, options.sample_mask = args->sample_mask & every,',
     'options.sample_mask = args->sample_mask & every,',
     None),
    ('掩码：两种掩码算成同一个着色器', MAC,
     '(options.masked ? 2 | (uint64_t)options.sample_mask << 32 : 0)',
     '(options.masked ? 2 : 0)',
     None),
    ('掩码：只写深度的没给', MAC, 'only_mask(dark ? 0 : masked ? args->sample_mask & every : NO_PIXELS)', 'only_mask(dark ? 0 : masked ? every : NO_PIXELS)', None),
    ('掩码：提前走的那条路没与上', TRANSLATOR, 'for (size_t at = 0; (at = body.find(leave, at)) != std::string::npos; at += with.size()) body.replace(at, leave.size(), with);', '', None),
    ('位置：挪反了', TRANSLATOR, 'const float2 o = at - 0.5f;', 'const float2 o = 0.5f - at;', None),
    ('位置：深度没跟着挪', TRANSLATOR, 'p.zw + dfdx(p.zw) * o.x + dfdy(p.zw) * o.y', 'p.zw', None),
    ('位置：centroid 整个盖住了也挑采样点', TRANSLATOR, 'return seen == keainie_all() ? float2(0.5f)', 'return false ? float2(0.5f)', None),
    ('解析：最小当最大', MAC, '(mode == 1 ? "min(v, "', '(mode == 9 ? "min(v, "', None),
    ('解析：平均没除', MAC, 'if (mode == 3) source_text +=', 'if (mode == 9) source_text +=', None),
    ('解析：深度只要一块的也整张解析', MAC, 'part.size.width == from.width && part.size.height == from.height;', 'true;', None),
    ('解析：模板那面读成深度', MAC, 'one->from_plane == KGPU_PLANE_STENCIL ? KGPU_PLANE_STENCIL : KGPU_PLANE_DEPTH;', 'KGPU_PLANE_DEPTH;', None),
    ('解析：另一面也写了', MAC, '[e setDepthStencilState:flat_depth(to_plane == KGPU_PLANE_DEPTH, to_plane == KGPU_PLANE_STENCIL)]', '[e setDepthStencilState:flat_depth(true, true)]', None),
    ('解析：不能当渲染目标的也直接画', MAC, 'const bool target = to.usage & MTLTextureUsageRenderTarget;', 'const bool target = true;', None),
    ('按面拷：没乘几倍', MAC, 'pitch = size.width * bytes * from.sampleCount;', 'pitch = size.width * bytes;', None),
    ('换格式拷：没乘几倍', MAC, 'NSUInteger pitch = across * from_bytes * samples,', 'NSUInteger pitch = across * from_bytes,', None),
    ('直接写贴图：不看第几级', MAC,
     'if (args->write) [texture replaceRegion:region mipmapLevel:args->mip',
     'if (args->write) [texture replaceRegion:region mipmapLevel:0',
     None),
    ('解析：两面一起拷回去', MAC, 'if (!has_stencil(to.pixelFormat))\n            [blitter() copyFromTexture:into', 'if (true)\n            [blitter() copyFromTexture:into', None),
    ('24 位深度：没补那半级', MAC, '(rest >= 0.5f ? 1u : 0u) - (rest < -0.5f ? 1u : 0u)', '(rest >= 0.0f ? 1u : 0u)', None),
    ('24 位深度：除成 2 的 24 次方', MAC, 'to[p.to + at.y * p.to_row + at.x] = x + x * 0x1p-24f;', 'to[p.to + at.y * p.to_row + at.x] = x;', None),
    ('24 位深度：高 8 位没遮掉', MAC, '& 0xffffffu) * 0x1p-24f', ') * 0x1p-24f', None),
    ('全局一致：等贴图的不隔', TRANSLATOR, 'if (stale.count(&inst) || waited(inst.value, r)) body +=', 'if (stale.count(&inst)) body +=', None),
    ('全局一致：等缓冲的不隔', TRANSLATOR, 'if (waited(value, r)) body +=', 'if (false) body +=', None),
    ('全局一致：转着看的也当每圈换一格', TRANSLATOR, 'bool good = false;', 'bool good = walks(0);', None),
    ('全局一致：有时才变的地址也当每圈都变', TRANSLATOR, 'if (at == makes.end() || v == phi.value) moves = false;', 'if (v == phi.value) continue;\n                if (at == makes.end()) moves = false;', None),
    ('全局一致：只看最里面那层圈', TRANSLATOR, 'for (unsigned b : loop_body[h]) // 每一层都看', 'for (unsigned b : loop_body[h]) if (std::none_of(loop_body.begin(), loop_body.end(), [&](const std::set<unsigned> &other) { return other.count(b) && other.size() < loop_body[h].size(); })) // 每一层都看', None),
]
WHOLE = [
    ('池子：入口不带', MAC, 'pooled<buffer_create>, pooled<release_object>, pooled<execute>, pooled<wait_idle>,\n    pooled<pipeline_create>, pooled<root_create>, pooled<sampler_create>, pooled<heap_create>, pooled<allocation_info>, pooled<texture_view>,', 'buffer_create, release_object, execute, wait_idle,\n    pipeline_create, root_create, sampler_create, heap_create, allocation_info, texture_view,', None),
    ('池子：做完的回调不带', MAC, '^(id<MTLCommandBuffer> ran) {\n            @autoreleasepool {\n                if (FILE *log = submit_log()) {', '^(id<MTLCommandBuffer> ran) {\n            {\n                if (FILE *log = submit_log()) {', None),
    ('视图的形状：直接绑的对不上也不换', MAC, 'if (f.texture && d->shift != shape_declared(r.shape))', 'if (false)', None),
    ('视图的形状：数组的格子不备头一层', MAC, 'if (single) d->gpu = single.gpuResourceID._impl;', '', None),
    ('视图的形状：从堆里取数组拿成单张的句柄', TRANSLATOR, 'r.cls != CLASS_SAMPLER && r.shape >= 6 && r.shape <= 9', 'false', None),
    ('视图的形状：一层当整个看', MAC, 'type = MTLTextureType2DArray; break;', 'type = MTLTextureType2DArray, seen = 1; break;',
     '只有立方体的视图给数组用才看得出差别，那种没有定论，只记不比'),
    ('三维视图从第几片清起', WINDOWS, 'op->first_slice = slot->size & 0xffff;', 'op->first_slice = 0;', None),
    ('三维视图清几片', WINDOWS, 'op->slices = slot->size >> 16;', 'op->slices = 0;', None),
    ('质量档：全在正中的不收', WINDOWS, 'sample.Quality >= CENTER_SAMPLES', 'sample.Quality > CENTER_SAMPLES', None),
    ('质量档：什么都收', WINDOWS, 'return sample.Count <= 1 || !sample.Quality || sample.Quality >= CENTER_SAMPLES;', 'return true;', None),
    ('质量档：一倍的也管', WINDOWS, 'return sample.Count <= 1 || !sample.Quality', 'return !sample.Quality', None),
    ('质量档：问大小的时候不管', WINDOWS, 'if (!quality_known(desc.SampleDesc)) return false;', '', None),
    ('取位：带符号的到头了不管', TRANSLATOR, ' + " + from + " < 32u ? as_type<int>(', ' + " + from + " < 99u ? as_type<int>(', None),
    ('取位：起点不夹', TRANSLATOR, 'from = "(" + word(inst.args[2]) + " & 31u)", x =', 'from = "min(" + word(inst.args[2]) + ", 31u)", x =', None),
    ('取位：宽不夹', TRANSLATOR, 'wide = "(" + word(inst.args[1]) + " & 31u)", from', 'wide = "min(" + word(inst.args[1]) + ", 31u)", from', None),
    ('插位：底子不挖空', TRANSLATOR, ' + ") | (" + word(inst.args[4]) + " & ~" + mask + "));\\n"', ' + ") | " + word(inst.args[4]) + ");\\n"', None),
    ('乘法的高半截：带符号的当不带的', TRANSLATOR, '(op == 41 ? "mulhi(', '(op == 99 ? "mulhi(', None),
    ('除法：除以 0 的余数', TRANSLATOR, ' == 0u ? -1 : as_type<int>(" + a + " % "', ' == 0u ? 0 : as_type<int>(" + a + " % "', None),
    ('除法：除以 0 的商', TRANSLATOR, ' == 0u ? -1 : as_type<int>(" + a + " / "', ' == 0u ? 0 : as_type<int>(" + a + " / "', None),
    ('管线库：占着管线的引用', WINDOWS, 'if (one) InterlockedIncrement(&one->refs);', 'if (one) InterlockedIncrement(&one->refs), AddRef();', None),
    ('管线库：拿不到不清程序给的地方', WINDOWS, '    if (out) *out = NULL; \\\n    if (!desc ||', '    if (!desc ||', None),
    ('管线的身份：独立混合、多重采样那几格不比', WINDOWS, 'digest.eat(more);', '', None),
    ('管线的身份：关着的混合也比', WINDOWS, 'if (!blend.enable) blend = {};', '', None),
    ('管线的身份：关着的深度也比', WINDOWS, 'if (!args.depth_enable) args.depth_write = args.depth_func = 0;', '', None),
    ('管线的身份：关着的模板也比', WINDOWS, 'if (!args.stencil_enable) args.stencil_read_mask', 'if (false) args.stencil_read_mask', None),
    ('管线库：重名的照收', WINDOWS, 'if (find(name, length)) return E_INVALIDARG;', '', None),
    ('管线库：图形、计算不分', WINDOWS, 'LOAD_FROM_LIBRARY(!compute, compute_pipeline)', 'LOAD_FROM_LIBRARY(false, compute_pipeline)', '身份里已经有着色器，对不上照样不给；这一句是早点答'),
    ('管线库：拿出来的不记住', WINDOWS, 'if (entry && !before) forget(entry->live), entry->live = made->remember();', '', None),
    ('管线的身份：不看状态，只看着色器', WINDOWS, 'digest.eat((const uint8_t *)&args + from, to - from);', '', None),
    ('管线的身份：存下来的不核对', WINDOWS, 'return again.check == kept.check && kept.identity == identity ? S_OK : E_INVALIDARG;', 'return S_OK;', None),
    ('几条围栏：全到当任一个', WINDOWS, '? 1 : (LONG)count, (LONG)count + 1', '? 1 : 1, (LONG)count + 1', None),
    ('根签名读回：1.0 转 1.1 不写最松的标志', WINDOWS, '(version == 1 ? loose : dxbc::u32(r + 16))', '(version == 1 ? 0u : dxbc::u32(r + 16))', None),
    ('根签名读回：校验和不查', WINDOWS, 'if (memcmp(check, file + 4, sizeof check)) return E_INVALIDARG;', '', None),
    ('根签名读回：IUnknown 也给', WINDOWS, 'IsEqualGUID(iid, __uuidof(Interface)) ? reader->QueryInterface(iid, out) : E_NOINTERFACE', 'reader->QueryInterface(iid, out)', None),
    ('着色语言版本：贴图原子不往上报', TRANSLATOR,
     's.msl_version = std::max(s.msl_version, 31u);\n                std::string target, elem = component(r->element);\n                if (!texture_target(*r, inst, 3, target)) return;',
     'std::string target, elem = component(r->element);\n                if (!texture_target(*r, inst, 3, target)) return;', None),
    ('着色语言版本：比较交换不往上报', TRANSLATOR,
     's.msl_version = std::max(s.msl_version, 31u);\n                std::string target, elem = component(r->element);\n                if (!texture_target(*r, inst, 2, target)) return;',
     'std::string target, elem = component(r->element);\n                if (!texture_target(*r, inst, 2, target)) return;', None),
    ('着色语言版本：网格着色器不往上报', MAC, 'MAX(30u, MAX(vs.msl_version, gs.msl_version))', 'MAX(vs.msl_version, gs.msl_version)', None),
    ('掩码：原子操作一个采样点数一回', TRANSLATOR, 'put = "sample == ctz(kcover)"', 'put = "true"', None),
    ('掩码：总是第 0 个采样点数', TRANSLATOR, 'put = "sample == ctz(kcover)"', 'put = "sample == 0u"', None),
    ('掩码：丢弃以后还写', TRANSLATOR, 'const std::string turn = "kput && !kgone";', 'const std::string turn = "kput";', None),
    ('掩码：按采样点跑的没看掩码', TRANSLATOR, 'put = "((" + mask + " >> sample) & 1u) != 0u"', 'put = "true"', None),
    ('掩码：全盖掉的像素还写', TRANSLATOR, 'put = "kcover != 0u"', 'put = "true"', None),
    ('掩码：读到的覆盖没与上', TRANSLATOR, 'const std::string mask = options.masked ? " & "', 'const std::string mask = false ? " & "', None),
    ('掩码：声明了采样点号、没读的不算', TRANSLATOR, 'if (e.system_value == 12 || e.interpolation == 6', 'if (e.interpolation == 6', None),
    ('掩码：提前测的没改成后测', TRANSLATOR, 'if (s.early && options.masked && !s.writes && !drops && !own_mask && !options.alpha_mask) s.early = false;', '', None),
    ('掩码：提前测的不管有没有写都改成后测', TRANSLATOR, 'if (s.early && options.masked && !s.writes && !drops && !own_mask && !options.alpha_mask) s.early = false;', 's.early = false;', None),
    ('掩码：读到的覆盖是测完深度的', TRANSLATOR, 'const bool tested = s.early && atomics && !each;', 'const bool tested = s.early && !each;', None),
    ('掩码：比较交换没轮到的答 0', TRANSLATOR, 'if (op == 79) rest = only.empty()', 'if (op == 99) rest = only.empty()', None),
    ('掩码：波里没轮到的也算', TRANSLATOR, 'puts_guarded = atomics = true;\n        return turn;', 'puts_guarded = atomics = true;\n        return "";', None),
    ('波：凑 2x2 的道也算', TRANSLATOR, 'return "!simd_is_helper_thread()";', 'return "";', None),
    ('掩码：centroid 用 Metal 自己的', TRANSLATOR, 'if (!own_middle()) return from + ".interpolate_at_centroid()";', 'return from + ".interpolate_at_centroid()";', None),
    ('掩码：一个都没盖住的取正中', TRANSLATOR, 'return seen ? seen : mask & keainie_all();', 'return seen ? seen : keainie_all();', None),
    ('掩码：一个都没盖住的取第 0 个采样点', TRANSLATOR, 'return seen ? seen : mask & keainie_all();', 'return seen ? seen : 1u;', None),
    ('强制采样数：不理', MAC, 'const bool forced = !drawn && args->forced_samples &&', 'const bool forced = false && args->forced_samples &&', None),
    ('掩码：全盖掉的还跑', MAC, 'const bool shut = masked && !(args->sample_mask & every);', 'const bool shut = false;', None),
    ('掩码：没有目标的也盖', MAC, 'const bool masked = drawn && ', 'const bool masked = ', None),
    ('掩码：自己写了覆盖还换透明度', MAC, 'desc.alphaToCoverageEnabled = args->alpha_to_coverage && !shut && !std::any_of(', 'desc.alphaToCoverageEnabled = args->alpha_to_coverage && !shut || std::any_of(', None),
    ('16 位深度：清的时候没凑', MAC, '* 65535.0 + 0.5) + 0.25) / 65535.0', '* 65535.0) + 0.25) / 65535.0', None),
    ('计数器：减的答减之前的', TRANSLATOR, 'if (step != 1) call += " - 1u";', '', None),
    ('计数器：和缓冲用同一个地址', TRANSLATOR, 'at = resource_name(s.resources[counter]),', 'at = "((device atomic_uint *)" + resource_name(s.resources[direct->second]) + ")",', None),
    ('计数器：没有的也动', TRANSLATOR, 'ok = fact(counter, FACT_BYTES) + " != 0u";', 'ok = fact(counter, FACT_BYTES) + " != 77u";', None),
    ('计数器：过界的写没拦', TRANSLATOR, 'std::string only = target ? inside(*target, inst.args[op == 78 ? 3 : 2]) : "";', 'std::string only;', None),
    ('计数器：按下标挑的当没有', TRANSLATOR, 'ok = "(" + cell + ".meta & 255u) == "', 'ok = "(" + cell + ".meta & 255u) != "', None),
    ('计数器：缓冲从头看', MAC, 'f.offset = d->gpu - f.buffer.gpuAddress, f.size = d->size;', 'f.offset = 0, f.size = d->size;', None),
    ('计数器：清的时候偏移当计数器的地址', WINDOWS, 'counted ? slot->gpu - target->gpu_address : slot->offset;', '0;', None),
    ('比较采样：自己挑级的也用第 0 级', TRANSLATOR, 'op == 64 ? biased(*smp, "") : ""', 'op == 64 ? ", level(0)" : ""', None),
    ('比较采样：第 0 级的也自己挑', TRANSLATOR, '(op == 65 ? ", level(" + bias_of(*smp) + ")"', '(op == 65 ? biased(*smp, "")', None),
    ('比较采样：第 0 级的没加偏移', TRANSLATOR, '(op == 65 ? ", level(" + bias_of(*smp) + ")"', '(op == 65 ? std::string(", level(0)")', None),
    ('比较采样：定点深度的比较值没夹', TRANSLATOR, 'if (r.heap.empty()) return "(" + fact(r, FACT_UNORM) + " != 0u ? saturate("', 'if (r.heap.empty()) return "(" + fact(r, FACT_UNORM) + " == 77u ? saturate("', None),
    ('比较采样：小数深度的比较值也夹', MAC, 'f.unorm = d->format == 46 || d->format == 56;', 'f.unorm = true;', None),
    ('比较采样：Gather 当成采样', TRANSLATOR, '(op == 74 ? ".gather_compare("', '(op == 99 ? ".gather_compare("', None),
    ('细节层：没算偏移', TRANSLATOR, '", " + coord + ") + " + bias_of(*smp);', '", " + coord + ")";', None),
    ('细节层：夹和不夹反了', TRANSLATOR, 'if (clamped) {\n                const std::string least', 'if (!clamped) {\n                const std::string least', None),
    ('细节层：上限说了算', TRANSLATOR, 'lod = "max(max(" + least + ", 0.0f), min(min(" + most', 'lod = "min(max(" + least + ", 0.0f), min(min(" + most', None),
    ('采样器：偏移没给着色器', MAC, 'case kdxil::FACT_BIAS: to = f.lod[0]; break;', 'case kdxil::FACT_BIAS: to = 0; break;', None),
    ('采样器：写死在根签名里的没给偏移', MAC, 'f.sampler = at.sampler, memcpy(f.lod, at.lod, sizeof f.lod);', 'f.sampler = at.sampler;', None),
    ('采样器：给了梯度的没加偏移', TRANSLATOR, '" = exp2(" + bias_of(*smp) + ")', '" = exp2(0.0f * " + bias_of(*smp) + ")', None),
    ('采样器：给了级的没加偏移', TRANSLATOR, '(op == 62 ? ", level(" + bias_of(*smp) + " + " + name(inst.args[10])', '(op == 62 ? ", level(" + name(inst.args[10])', None),
    ('循环里反复读：平常地读', TRANSLATOR, 'if (read_again(value, r)) {', 'if (false) {', None),
    ('顶点缓冲：不避开着色器的资源', MAC, 'if (r.buffer && r.slot < 31) used |= 1u << r.slot;', '', None),
    ('没设的堆：当成画不了', MAC, 'set_buffer(stage, heaps[h.samplers] ?: blank_buffer(), 0, h.slot);', 'if (!heaps[h.samplers]) return no("没设堆");\n                set_buffer(stage, heaps[h.samplers], 0, h.slot);', None),
    ('24 位深度和普通贴图：位照搬', WINDOWS, 'if (op->from_plane == KGPU_PLANE_ALL) deep(target, op->to_plane);', '', None),
    ('进位：相等也算', TRANSLATOR, '+ v + ") < " + a : a', '+ v + ") <= " + a : a', None),
    ('借位：没答', TRANSLATOR, ': a + " < " + b)', ': std::string("false"))', '没有问借位的题：HLSL 里写不出 USubb（AddUint64 只有加），dxc 只在 64 位减拆开时才出'),
    ('msad：参考是 0 的也算', TRANSLATOR, 'select(absdiff(r, x), uint4(0), r == 0u)', 'absdiff(r, x)', None),
    ('采样点：没减正中', TRANSLATOR, 'i) - 0.5f : float2(0.0f);', 'i) : float2(0.0f);', None),
    ('采样点：贴图的表错一格', TRANSLATOR, 'keainie_places[samples + i]', 'keainie_places[samples + (i ^ 1u)]', None),
    ('插值：挪的方向反了', TRANSLATOR, '<< 28 >> 28) / 16.0f + 0.5f)', '<< 28 >> 28) / -16.0f + 0.5f)', None),
    ('插值：平常的读也跟着挪', TRANSLATOR, 'std::string at = from + ".interpolate_at_center()";', 'std::string at = from + ".interpolate_at_offset(float2(0.0f))";', None),
    # 别弄坏「起点」（FACT_START）：那会拿别人的描述符当缓冲去读，显卡出错重启（12-22 试过一次）。只弄坏下标：读的还是自己那一排
    # 老字节码。不弄坏循环的条件（会转不出来）、句柄的下标（会拿到别人的描述符）
    ('老字节码：丢弃的条件反了', OLD, '(token >> 18) & 1 ? v : make(2, 12, type_bool, { v, truth(true) }) });\n            return true;', '(token >> 18) & 1 ? make(2, 12, type_bool, { v, truth(true) }) : v });\n            return true;', None),
    ('老字节码：先取负再取绝对值', OLD, 'if (o.negative) v = make(2, 1, type_real', 'if (o.negative && !o.absolute) v = make(2, 1, type_real', None),
    ('老字节码：整数按小数取负', OLD, 'if (want == WHOLE) return make(2, 1, type_int', 'if (false) return make(2, 1, type_int', None),
    ('老字节码：没有 _sat', OLD, 'if (saturate) v = call(', 'if (false) v = call(', None),
    ('老字节码：_sat 按快速数学算', OLD, '{ as_real(v) }, true);', '{ as_real(v) });', '快速数学下系统的编译器现在也把 NaN 夹成 0，可是没有文档保证'),
    ('老字节码：带符号的位段补 0', OLD, 'right = op == 138 ? 8 : 9', 'right = 8', None),
    ('老字节码：塞位段不清底子', OLD, 'bits(10, whole_of(4, c), bits(12, mask, whole(0xffffffff)))', 'whole_of(4, c)', None),
    ('老字节码：余数答成商', OLD, 'rest[c] = bits(5, a, b)', 'rest[c] = bits(3, a, b)', None),
    ('老字节码：不相等不认 NaN', OLD, 'compares(14, true)', 'compares(6, true)', None),
    ('老字节码：采样偏移不带符号', OLD, 'offsets[d] = (int)(e << (19 - 4 * d)) >> 28', 'offsets[d] = (int)(e >> (9 + 4 * d) & 7)', None),
    ('老字节码：算出来的偏移反了', OLD, 'place[d] = make(2, 0, type_real, { place[d], make(2, 4', 'place[d] = make(2, 1, type_real, { place[d], make(2, 4', None),
    ('老字节码：细节层夹不夹反了', OLD, 'truth(which == 0)', 'truth(which == 1)', None),
    ('老字节码：读出来的不按重排放', OLD, 'return extract(got, from.component(c), type); });', 'return extract(got, c, type); });', None),
    ('老字节码：取空的当成添', OLD, 'whole(op == 178 ? 1 : 0xffffffff)', 'whole(1)', None),
    ('老字节码：答原值的取大取小反了', OLD, '{ 0, 1, 2, 3, 8, 9, 5, 4, 7, 6 }', '{ 0, 1, 2, 3, 8, 9, 4, 5, 6, 7 }', None),
    ('老字节码：不答原值的取大取小反了', OLD, '{ 1, 2, 3, 9, 0, 5, 4, 7, 6 }', '{ 1, 2, 3, 9, 0, 4, 5, 6, 7 }', None),
    ('老字节码：组共享的取大取小反了', OLD, '{ 1, 3, 5, 6, 8, 7, 10, 9, 0 }', '{ 1, 3, 5, 6, 7, 8, 9, 10, 0 }', None),
    ('老字节码：插值方式不看', OLD, '.interpolation = one.second', '.interpolation = one.second == 1 ? 1 : 2', None),
    ('老字节码：按下标写的输出错一个', OLD, 'choose(equal(which, whole(w->first + k)), as_whole(v)', 'choose(equal(which, whole(w->first + (k ^ 1))), as_whole(v)', '新的 fxc 把按下标写的输出先放进数组再逐个搬出去，直接写的写法编不过（X3500 一类），出不了题'),
    ('老字节码：按下标读的输入错一个', OLD, 'choose(equal(which, whole(w->first + k)), one, v)', 'choose(equal(which, whole(w->first + (k ^ 1))), one, v)', None),
    ('老字节码：横竖的导数反了', OLD, '? 83 : op == 12 || op == 124 ? 84', '? 84 : op == 12 || op == 124 ? 83', None),
    ('老字节码：按采样点插值当成重心', OLD, 'op == 203 ? 87 : op == 204 ? 88 : 89', 'op == 203 ? 87 : 89', None),
    ('老字节码：msad 两边反了', OLD, '{ whole_of(1, c), whole_of(2, c), whole_of(3, c) }); });\n            return true;\n        case 11:', '{ whole_of(2, c), whole_of(1, c), whole_of(3, c) }); });\n            return true;\n        case 11:', None),
    ('老字节码：不先测深度', OLD, 's.early = s.stage == STAGE_PIXEL && (flags & 4);', '', None),
    ('老字节码：缓冲的步长答 0', OLD, 'whole(o[1].component(c) == 1 ? stride : 0)', 'whole(0)', 'fxc 自己就把步长算成常数了，不去问'),
    ('老字节码：一律快速数学', OLD, 'exact = strict || ((token >> 19) & 15);', 'exact = false;', '差的只是最后几位，题只比六位有效数字'),
    ('老字节码：远的近的反了', OLD, 'kind == DEPTH_LESS ? 18 : kind == DEPTH_GREATER ? 19', 'kind == DEPTH_LESS ? 19 : kind == DEPTH_GREATER ? 18', None),
    ('老字节码：switch 不接着往下走', OLD, 'if (op == 10) f.cases[0] = f.label;', 'if (op == 10) f.cases[0] = f.exit, link(f.from, f.exit);', None),
    ('条带：出的单数个三角形换前两个', TRANSLATOR, ': uint3(em.n - 2u, em.n, em.n - 1u)', ': uint3(em.n - 1u, em.n - 2u, em.n)', None),
    ('条带：进的单数个三角形换前两个', TRANSLATOR, '(odd && k > 0u) seq = start + 3u - k;', '(odd && k < 2u) seq = start + 1u - k;', None),
    ('剪裁：几组放在同一处', TRANSLATOR, 'body += "    out.kclip[" + std::to_string(clip_place(s, *e))', 'body += "    out.kclip[" + std::to_string(0 * clip_place(s, *e))', None),
    ('曲面细分：逆时针铺的也按顺时针', TRANSLATOR, '(hs.shape == 4 ? ".xzy" : "")', '(hs.shape == 9 ? ".xzy" : "")', None),
    ('曲面细分：老字节码这一段把别的段写的清了', OLD, '|| (whole_patch && !own_constants.count(places[k][c]))', '', None),
    ('曲面细分：老字节码一段只跑一遍', OLD, 'case 153:', 'case 9153:', None),
    ('曲面细分：第几块不加实例', TRANSLATOR, 'const uint prim = tg % kd.prims, inst = tg / kd.prims;', 'const uint prim = tg % kd.prims, inst = 0u * tg;', None),
    ('曲面细分：像素着色器的图元号总是 0', TRANSLATOR, 'kp.kprimitive = patch.primitive;', 'kp.kprimitive = 0u * patch.primitive;', None),
    ('曲面细分：两个阶段看同一份资源', MAC, 'pipeline->object_threads ? 3 : 4, made->geometry', 'pipeline->object_threads ? 2 : 4, made->geometry', None),
    ('曲面细分：里头没有至少切两段', 'dxil/tess.h', 'KWAY < 3 ? 2u * KONE', 'KWAY < 3 ? 1u * KONE', None),
    ('曲面细分：对不上的域也给管线', TRANSLATOR, 'hull[0].domain == ds.domain && ', '', '域不一样，细分数的个数也一定不一样，后面比签名那句也拦得下；留着防做坏的字节码'),
    ('曲面细分：对不上的控制点数也给管线', TRANSLATOR, 'hull[0].points_out == ds.points_in &&', 'true &&', None),
    ('曲面细分：只有一个着色器也给管线', WINDOWS, 'if (!desc->HS.pShaderBytecode != !desc->DS.pShaderBytecode || ', 'if (', None),
    ('曲面细分：拓扑种类不查', WINDOWS, ' || !desc->HS.pShaderBytecode != (desc->PrimitiveTopologyType != D3D12_PRIMITIVE_TOPOLOGY_TYPE_PATCH)', '', None),
    ('曲面细分：根签名没许的输入布局也收', WINDOWS, 'if (desc->InputLayout.NumElements && desc->pRootSignature && ', 'if (false && desc->pRootSignature && ', None),
    ('曲面细分：外壳几段同一份资源各起各的名字', TRANSLATOR, 'prefixes.push_back("khs_");', 'prefixes.push_back(h.name_space + "_");', None),
    ('曲面细分：原样递过去的外壳还照另一个函数的块数', TRANSLATOR, 'module.body[0].code = 10, module.blocks = 1;', 'module.body[0].code = 10;', '几个进、几个出原样递的，dxc、fxc 都照样写出那个函数（tess_pass），出不了题；格式里允许没有'),
    ('曲面细分：剪裁距离总接头一组', TRANSLATOR, '(clips && (to.system_value == 6', '(false && clips && (to.system_value == 6', None),
    ('曲面细分：断开值以后没有的图元照铺', TRANSLATOR, '"        if (kstart == ~0u) {', '"        if (false) {', None),
    ('老字节码：算插值的按下标读找错了种类', OLD, 'range_of(i, INPUT)', 'range_of(i, TEMP)', '按算出来的下标取插值，真 Windows 的软件渲染器自己答得不对，那一行只记不比（info_old_eval_index）'),
    ('状态流：没说深度的也当开着', WINDOWS, 'if (!depth_said && graphics.DSVFormat', 'if (false && depth_said && graphics.DSVFormat', None),
    ('状态流：没有深度格式的一律当关着', WINDOWS, 'if (!depth_said && graphics.DSVFormat', 'if (graphics.DSVFormat', None),
    ('断开值：表里不看块里断开过', TRANSLATOR, 'run = seen.y ? seen.w : after,', 'run = after,', None),
    ('断开值：块里断开以后凑成的不算', TRANSLATOR, 'whole += seen.z,', 'whole += 0u * seen.z,', None),
    ('断开值：有断开的也当没有', TRANSLATOR, 'if (!kd.cuts[0].y) return true;', 'if (true) return true;', None),
    ('断开值：进块时连着几个当 0', TRANSLATOR, 'run = kd.cuts[low + 1u].x,', 'run = 0u * kd.cuts[low + 1u].x,', None),
    ('断开值：条带跨块的照列表数', TRANSLATOR, 'whole += kd.strip ? max(after, n - 1u)', 'whole += false ? max(after, n - 1u)', None),
    ('断开值：没有的图元照画', TRANSLATOR, 'if (prim >= kd.cuts[0].x) return false;', '', '块里找不到，数到头一样答没有；这一句只是省事'),
    ('原子的先后：不说要写', MAC, 'if (writes) will_write(stage, texture);', '', None),
    ('视图的形状：视图身上挂的视图不还', MAC, '            drop_views(view);\n            strike(view);', '            strike(view);', None),
    ('常数表：没有分支的着色器漏掉', TRANSLATOR, '        find_tables();\n        find_stale();', '        find_stale();', None),
    ('常数表：照旧先清零再一格一格填', TRANSLATOR, '        find_tables();\n        // 循环', '        // 循环', None),
    ('常数表：前面留着别的写也写进初值', TRANSLATOR, 'if (plain && !kept.count(cell->second)) table', 'if (plain) table', None),
    ('常数表：读过以后再填的也写进初值', TRANSLATOR, 'if (inst.code == 20 || settled.count(table->first)) continue;', 'if (inst.code == 20) continue;', None),
    ('常数表：后面还有人写也当常量', TRANSLATOR, 'if (table != tables.end() && !laid.count(&inst)) table->second.fixed = false;', '', None),
    ('常数表：空着的格子不占位', TRANSLATOR, 'for (; next < cell.first; next++) list += "0, ";', 'next = cell.first;', None),
    ('抄来的数组：起点不算', TRANSLATOR, 'row = std::to_string(from.row) + "u + ";', 'row = "0u + ";', None),
    ('抄来的数组：每转挪几行不算', TRANSLATOR, '(from.step == 1 ? "" : " * " + std::to_string(from.step) + "u")', '""', None),
    ('抄来的数组：每转三格的列不算', TRANSLATOR, '+ i + " % " + wide + "])"', '+ i + " % 1u])"', None),
    ('抄来的数组：两块缓冲当一块', TRANSLATOR, ' || source != found.source)', ')', None),
    ('抄来的数组：转了向的照收', TRANSLATOR, 'if (cell.second != first + cell.first) return false;', '(void)cell;', None),
    ('抄来的数组：不认堆里取的', TRANSLATOR, 'int_constant(taken->args[0]) != 218) return false;', 'int_constant(taken->args[0]) != 9999) return false;', '只是照旧建数组，答案一样'),
    ('抄来的数组：没抄满的照收', TRANSLATOR, 'if (last.extra[yes ? 0 : 1] != turning) return !left;', 'if (last.extra[yes ? 0 : 1] != turning) return true;', '没抄过的格读到什么没有规定，出不了题；拦着是因为常量缓冲可能没那么大，显卡会缺页'),
    ('抄来的数组：有时候才抄的照收', TRANSLATOR, 'sure = sure && b != turning && dom.above(turning, b);', 'sure = sure && b != turning;', '同上：没抄的时候读到什么没有规定；拦着是因为那时候句柄可能根本是坏的'),
    ('类型缓冲：不加起点', TRANSLATOR, '" ? " + i + " + " + first + " : "', '" ? " + i + " + 0u * " + first + " : "', None),
    ('类型缓冲：过了界的不拦', TRANSLATOR, 'return "(" + i + " < " + typed_count(r) + " ? "', 'return "(" + i + " < max(" + typed_count(r) + ", ~0u) ? "', None),
    ('类型缓冲：堆里取的不拦', TRANSLATOR, 'fact(r, FACT_COUNT) : "(" + r.heap + ".size >> ("', 'fact(r, FACT_COUNT) : "(~0u >> 0u * " + r.heap + ".size >> ("', None),
    ('类型缓冲：第几个窗不算', MAC, 'const uint64_t window = offset / bytes / kdxil::TYPED_WINDOW;', 'const uint64_t window = 0;', None),
    ('类型缓冲：个数当字节数', MAC, 'd->size = count * format_bytes(d->format);', 'd->size = count;', None),
    ('类型缓冲：不分能不能写', MAC, 'one.dxgi == dxgi && one.write == write && one.window == window', 'one.dxgi == dxgi && one.window == window',
     '建视图时没说要写的，苹果的显卡照样写得进去，答案一样；规矩不许，开了命令检查它会说'),
    ('类型缓冲：不分格式', MAC, 'one.dxgi == dxgi && one.write == write && one.window == window', 'one.write == write && one.window == window', None),
    ('不光栅化：照样数', MAC, 'const bool dark = !args->ps && !args->depth_enable && !args->stencil_enable;', 'const bool dark = false;', None),
    ('视口：只设头一个', MAC, "return pipeline && pipeline->picks_view ? KGPU_MAX_VIEWPORTS : 1;", "return pipeline ? 1 : 1;", None),
    ('视口：没设的裁剪框照画', MAC, "i < count && i < viewport_count && i < scissor_count; i++", "i < count && i < viewport_count; i++", None),
    ('视口：没设的视口照画', MAC, "i < count && i < viewport_count && i < scissor_count; i++", "i < count && i < scissor_count; i++", None),
    ('视口：同一趟里换管线不重设', MAC, "if (views_set != views_wanted()) apply_viewports(), apply_scissors();", "", None),
    ('视口：多设几个以后裁剪框不重设', MAC, "if (changed) r.apply_scissors();", "(void)changed;", None),
    ('视口：读到的是夹过的', MAC, "options.view_from = geometry ? 1 : 2;", "options.view_from = 0;", None),
    ('视口：层号读到的是夹过的', MAC, "options.layer_from = geometry ? 1 : 2;", "options.layer_from = geometry ? 1 : 0;", None),
    ('视口：给 0 个的不理', WINDOWS, "if (count > KGPU_MAX_VIEWPORTS || (count && !viewports)) return;", "if (count > KGPU_MAX_VIEWPORTS || !count || !viewports) return;", None),
    ('视口：ClearState 不清视口', WINDOWS, "RSSetViewports(0, NULL), RSSetScissorRects(0, NULL);", "", None),
    ('间接：根常量换成的那份不挪', MAC, "root.spread_offset = 256 * (uint64_t)i, root.changed", "root.spread_offset = 0, root.changed", None),
    ('间接：没换的根常量不带上', MAC, "memcpy(plans.back().base, root.constants[one.index].data(), 4 * MIN(root.constants[one.index].size(), (size_t)64));", "", None),
    ('间接：带计数的根常量读整理过的', MAC, "!r.spread_constants(root, ind, extra, given, most)", "!r.spread_constants(root, ind, extra, source, most)", None),
    ('间接：做完了根常量不清', MAC, "memset(root.constants[extra[i].index].data() + extra[i].offset, 0, 4 * (size_t)extra[i].count), root.changed", "root.changed", None),
    ('间接：摊开的做完了不清', MAC, "for (uint32_t i = 0; extra && i < ind->extra; i++) set(extra[i], nullptr);", "", None),
    ('间接：摊开的不看计数', MAC, "n < MIN(count, ind->max_count) && ", "n < ind->max_count && ", None),
    ('间接：索引总当 16 位的', MAC, "w[3] == 42 ? 4u : 2u", "2u", None),
    ('间接：顶点缓冲的步长和大小弄反', MAC, "address, one.index, w[3], w[2], 0 }", "address, one.index, w[2], w[3], 0 }", None),
    ('间接：根参数的次序不查', WINDOWS, " && index * 256ull + offset >= root_from;", ";", None),
    ('间接：不要根签名的给了也行', WINDOWS, "!root != !root_from || ", "(!root && root_from) || ", None),
    ('间接：顶点缓冲的槽重了不管', WINDOWS, " && !(slots >> arg.VertexBuffer.Slot & 1);", ";", None),
    ('间接：索引缓冲配什么画都行', WINDOWS, "sig->kind = KGPU_INDIRECT_DRAW, good = good && !has_index; break;", "sig->kind = KGPU_INDIRECT_DRAW; break;", None),
    ('清零：单独建的不清', WINDOWS, "args.zeroed = !heap && !(heap_flags & D3D12_HEAP_FLAG_CREATE_NOT_ZEROED);", "args.zeroed = 0;", None),
    ('清零：放在堆里的不清', MAC, "if (heap ? take_from_heap(", "if (heap ? false && take_from_heap(", None),
    ('清零：堆里占过的也清', MAC, "    taken[from] = to;\n    return first;", "    taken[from] = to;\n    return true;", None),
    ('清零：只清头一级', MAC, "for (NSUInteger mip = 0; mip < texture.mipmapLevelCount; mip++) {\n            const MTLSize size", "for (NSUInteger mip = 0; mip < 1; mip++) {\n            const MTLSize size", None),
    ('清零：画布只清头一层', MAC, "if (!many && layers > 1) pass.renderTargetArrayLength = layers;", "", None),
    ('清零：模板不清', MAC, "if (stencil) whole(pass.stencilAttachment), pass.stencilAttachment.clearStencil = 0;", "", None),
    ('清零：大的只拷头几行', MAC, "y < size.height; y += rows)\n                    [blit", "y < 1; y += rows)\n                    [blit", None),
    ('清零：三维的只拷头几层', MAC, "layer < layers; layer += sheets)", "layer < 1; layer += sheets)", None),
    ('断开值：带几何着色器的不断', MAC, "d.cut = pipeline->strip_cut == 1 ? 0xffff : pipeline->strip_cut == 2 ? 0xffffffff : 0;", "d.cut = 0;", None),
    ('断开值：带几何着色器的照索引宽断', MAC, "d.cut = pipeline->strip_cut == 1 ? 0xffff : pipeline->strip_cut == 2 ? 0xffffffff : 0;", "d.cut = pipeline->strip_cut ? index.bytes == 4 ? 0xffffffff : 0xffff : 0;", None),
    ('断开值：断开以后绕向不从头算', TRANSLATOR, "odd = kd.strip && ((run - ", "odd = kd.strip && ((at + 1u - ", None),
    ('断开值：列表断开以后不扔半个', TRANSLATOR, 'kd.first + at) == kd.cut) run = 0u;', 'kd.first + at) == kd.cut) run = kd.strip ? 0u : run;', None),
    ('断开值：从头数不加起点', TRANSLATOR, "kindex(kd, kib, kd.first + at) == kd.cut) run", "kindex(kd, kib, at) == kd.cut) run", None),
    ('断开值：列表时不加起点', TRANSLATOR, "kindex(kd, kib, kd.first + at) == kd.cut) {", "kindex(kd, kib, at) == kd.cut) {", None),
    ('剪裁：几何着色器抄错一组', TRANSLATOR, '"] = o.kclip[" + std::to_string(clip_place(s, e) + c) + "];\\n";', '"] = o.kclip[" + std::to_string(c) + "];\\n";', None),
    ('剪裁：几何着色器读错一组', TRANSLATOR, 'std::to_string(clip_place(vs, v) + r * v.columns + c)', 'std::to_string(r * v.columns + c)', None),
    ('自己的先后：不加 fence', TRANSLATOR, 'if (stale.count(&inst) || waited(inst.value, r)) body +=', 'if (waited(inst.value, r)) body +=', None),
    ('自己的先后：做过原子的不声明 coherent', TRANSLATOR, 'if (r.shared || coherent.count(n) || (coherent_cell && r.heap == "?")) access +=', 'if (r.shared) access +=', None),
    ('自己的先后：按下标挑的不声明 coherent', TRANSLATOR, 'coherent_cell = coherent_handles.count(value), wide_cell', 'coherent_cell = false, wide_cell', None),
    ('自己的先后：绕一圈回来的不算', TRANSLATOR, 'if (grew && !queued[q])', 'if (false)', None),
    ('自己的先后：没有分支的不看', TRANSLATOR, '        find_tables();\n        find_stale();', '        find_tables();', None),
    ('自己的先后：隔了一排里的一张就当都落地了', TRANSLATOR, 'return own.index == NONE || (old.index', 'return true || (old.index', '显卡上量不出来（rows 第五个数就是考它的）：这块显卡上一道 fence() 把几张都落地了；文档只说管这一张，照文档的来'),
    ('自己的先后：原子答的不判', TRANSLATOR, 'if (asked.count(&inst)) body +=', 'if (false) body +=', None),
    ('自己的先后：64 位的写完不看着', TRANSLATOR, '(settles.count(&inst) ? watch : "")', '""', None),
    ('自己的先后：后面要写的 64 位，写以前不看一眼', TRANSLATOR, 'if (wary.count(&inst)) body +=', 'if (false) body +=', '显卡上量不出来（7900 万次 0 错）；可是本来就够大的，一看就当看到了，拦不住是推得出来的，多看一眼不花时间'),
    ('自己的先后：读完紧跟着写不隔', TRANSLATOR, 'steps[i].what == Own::READ ? own.what == Own::READ || waits(own, i)', 'steps[i].what == Own::READ ? true', None),
    ('自己的先后：写的都当等到了', TRANSLATOR, 'if (!prove || (looped[old.block]', 'if (true) return true;\n            if (!prove || (looped[old.block]', None),
    ('自己的先后：循环里前几圈的也当等到了', TRANSLATOR, '(looped[old.block] && old.block != own.block)', '(false)', '显卡上量不出来（last 就是考它的，4 亿次 0 错）：多转几圈，前几圈的早落地了；没有哪条文档这么保证'),
    ('自己的先后：别的线程隔着组屏障做的不管', TRANSLATOR, '(old.what == Own::TURN && together)', '(false)', '显卡上量不出来（group 就是考它的，2 亿组 0 错）：这块显卡上组屏障自己就等原子落地；文档没这么保证'),
    ('自己的先后：64 位的读过一次就当了结了', TRANSLATOR, '|| wary.count(steps[i].inst)) loose', '|| settles.count(steps[i].inst)) loose', '显卡上量不出来，同「写以前不看一眼」'),
    ('自己的先后：高半截相等的也当只为省事', TRANSLATOR, '(ordered && equal)', 'false', None),
    ('描述符堆里的 64 位：声明成 32 位的', TRANSLATOR, 'wide_cell = wide_handles.count(value);\n            std::string declared', 'wide_cell = false;\n            std::string declared', None),
    ('描述符堆里的 64 位：读出来不拆', TRANSLATOR, 'if (wide_handles.count(value)) wide_cells.insert(r.heap);', '', None),
    ('描述符堆里的 64 位：同一排按下标读的也当 64 位', TRANSLATOR, ' != 0 : wide_cell;', ' != 0 : wide_cell || wide.count(std::make_pair((unsigned)r.cls, r.id));', None),
    ('描述符堆里的 64 位：不报能做', WINDOWS, 'options->AtomicInt64OnDescriptorHeapResourceSupported = info.wide_texture_atomics != 0;', '', None),
    ('缓冲上的 64 位加：不进位', TRANSLATOR, 'high += " + uint(" + x + "_low + " + x + ".x < " + x + ".x)";', '', None),
    ('缓冲上的 64 位：两半都做在低半截', TRANSLATOR, 'half + " + 1, " + high', 'half + " + 0, " + high', None),
    ('缓冲上的 64 位加：答的原值不洗', TRANSLATOR, 'lane_index = true, low = "simd_shuffle(" + low + ", ushort(lane))";', 'lane_index = true;', '显卡上量不出来（last_wide_buffers 第七个数就是考它的）：苹果的编译器把全组一样的原子合成一次以后，原值要拿去当下标、判分支才会当成全组一样，32 位的那几题会错；这里只拿去比大小，同一个道理，不赌'),
    ('自己的先后：走另一边来的也当等到了', TRANSLATOR, 'bits &= arg(k);', 'bits = k ? bits | arg(k) : arg(k);', '显卡上量不出来（rows 第六个数就是考它的）：中间那个分支够让读先做完；没有哪条文档这么保证，照推得出来的来'),
    ('自己的先后：坐标不是同一个值就当不是同一格', TRANSLATOR, 'return a != NONE && b != NONE && m.constant(a) && m.constant(b) && int_constant(a) != int_constant(b);', 'return a != b;', None),
    ('自己的先后：读的都当是只为省事看一眼', TRANSLATOR, 'look[i] = alike && kind != NONE && only_a_look(', 'look[i] = (alike && kind != NONE) || only_a_look(', None),
    ('自己的先后：算出来的都当靠着', TRANSLATOR, 'if (inst.code != 2 || inst.args.size() != 2) return Carry::NOTHING;', 'if (inst.code == 2 && inst.args.size() == 2 && inst.opcode != 0 && inst.opcode != 1) return Carry::EITHER;\n        if (inst.code != 2 || inst.args.size() != 2) return Carry::NOTHING;', '写不出题：x - x、乘 65536 两回这种，dxc、fxc 自己先折掉了；折不掉的，Metal 的编译器折掉以后写就不等了'),
    ('自己的先后：分成两句写的屏障不算等过', TRANSLATOR, 'together |= (mode & 7) != 0;', 'together |= (mode & 1) && (mode & 6);', '同上，group 的第二个数考它'),
    ('自己的先后：取大取小混着的不等', TRANSLATOR, 'same_resource(steps[i], steps[j])) settles.insert(steps[i].inst), wary', 'false) settles.insert(steps[i].inst), wary', None),
    ('自己的先后：64 位的缓冲分两次读', TRANSLATOR, 'if ((ulong(p) & 7ul) == 0ul) return', 'if (false) return', None),
    ('自己的先后：消得掉的也当靠着', TRANSLATOR, 'bits = (arg(0) & ~taint(1)) | (arg(1) & ~taint(0));', 'bits = arg(0) ^ arg(1);', None),
    ('自己的先后：同一格读两次当两回事', TRANSLATOR, 'own != step_of.end() ? clash[own->second][w] : 0', 'own != step_of.end() && own->second / 64 == w ? 1ull << (own->second % 64) : 0', None),
    ('自己的先后：连乘小数也当靠着', TRANSLATOR, 'return Carry::NOTHING; // 乘的都不算', 'if (inst.opcode == 2 && m.constant(inst.args[1]) && m.constant(inst.args[1])->kind == Constant::Float) return Carry::ONE;\n        return Carry::NOTHING; // 乘的都不算', '写不出题（cancel 第六个数想考它）：dxc 自己先把两个小数合成 0 了。手写的字节码量过，2097 万条线程里错 54%'),
    ('64 位原子：两种混着的又做不了', TRANSLATOR, 's.notes.push_back("一个缓冲上', 's.missing.push_back("一个缓冲上', None),
    ('全局一致：只声明、不隔', TRANSLATOR, 'if (!shared_far) return;', 'return;', None),
    ('全局一致：只隔、不声明', TRANSLATOR, 'for (const Resource &r : s.resources) shared_far |= r.shared;', 'for (Resource &r : s.resources) shared_far |= r.shared, r.shared = false;', '显卡上量不出来：这块显卡上隔了设备一级的栅栏就看得到；Metal 着色语言规格说别的组要看得到得声明成 coherent(device)，照规格来'),
    ('全局一致：描述符堆里取的不认', TRANSLATOR, '& 0x5000) == 0x5000', '& 0x5000) == 0x15000', None),
    ('全局一致：原子前后不隔', TRANSLATOR, 'const bool counts = op == 70 || op == 78 || op == 79;', 'const bool counts = false;', None),
    ('缓冲上的 64 位：两种混在一格也做', TRANSLATOR, 'if (was == kind || ', 'if (true || was == kind || ', None),
    ('没写类型的两个 32 位：不按整数建', MAC, ' || args->dxgi_format == 15)', ')', None),
    ('没有目标：只当一个采样点', MAC, 'forced ? args->forced_samples : args->sample_count, 1u)', 'forced ? args->forced_samples : 1u, 1u)', None),
    ('没有目标：换了采样点数不断开', MAC, 'if (render && bare && (samples != bare || ', 'if (render && bare && (', None),
    ('没有目标：视口变大不断开', MAC, '(samples != bare || right > width || bottom > height)) end_render();', '(samples != bare)) end_render();', None),
    ('画布类型：对不上的不转', MAC, 'if (given && wants && given != wants)', 'if (false)', None),
    ('没有目标：空视图当成有', MAC, 'any |= targets.textures[i] != 0;', 'any = true;', None),
    ('剪裁：占两行的只接头一行', TRANSLATOR, 'v.system_value == 6 && r < std::max(v.rows, 1u); r++)', 'v.system_value == 6 && r < 1u; r++)', '题里顶点着色器写成两项各一行，占两行的在几何着色器那一边'),
    ('剪裁：几何着色器按行读错', TRANSLATOR, '"[" + std::to_string(row * g.columns + c) + "] = o.kclip["', '"[" + std::to_string(c) + "] = o.kclip["', None),
    ('波操作：循环里的也抄两份', TRANSLATOR, '|| (waves[b] && !loops.empty())', '', None),
    ('波操作：循环外的也合起来算', TRANSLATOR, '(waves[b] && !loops.empty())', 'waves[b]', None),
    ('64 位的波操作：进位丢了', TRANSLATOR, '(ulong(" + fn +\n                                 "v.x >> 16)) << 16)', '(ulong(" + fn +\n                                 "v.x >> 16) << 16))', None),
    ('64 位的波操作：不分正负', TRANSLATOR, 'unsigned_ ? ", 0u" : ", 0x80000000u"', 'unsigned_ ? ", 0u" : ", 0u"', None),
    ('64 位的波操作：低的一半不分高的一样不一样', TRANSLATOR, 'fn + "v.y == high ? v.x : " + (one[1] == \'i\' ? "~0u" : "0u") + "), high', 'fn + "v.x), high', None),
    ('64 位的波操作：前面的连自己也乘', TRANSLATOR, 'if (!before || nth < mine)', 'if (!before || nth <= mine)', None),
    ('问大小：过了界的照答', TRANSLATOR, 'const bool over = levels && ', 'const bool over = false && levels && ', None),
    ('采样点：过了界的照答', TRANSLATOR, '"i < get_num_samples() ? get_sample', '"i < 99u ? get_sample', None),
    ('switch：16 位的按 32 位写', TRANSLATOR, 'which = type == "int" ? ', 'which = type != "long" ? ', None),
    ('NaN：照快速数学编', STORE, 'if (keeps_nan) options.mathMode = MTLMathModeRelaxed;', '', None),
    ('NaN：无穷的小数部分答 0', TRANSLATOR, '== 0x7f800000u ? NAN : fract(', '== 0x7f800000u ? 0.0f : fract(', None),
    ('资源数组：总是第 0 个', TRANSLATOR, 'start + " + (" + word(index_value)', 'start + " + 0u * (" + word(index_value)', None),
]
FLOW = [
    ('流程：后面的块不看记号直接进', TRANSLATOR, 'const bool only = p.outs.size() == 1;', 'const bool only = true;', None),
    ('流程：循环末尾不看记号', TRANSLATOR, 'const bool turns = p.outs.size() == 1;', 'const bool turns = true;', None),
    ('流程：按块号排、不按逆后序', TRANSLATOR, 'order[post[i]] = (unsigned)(post.size() - 1 - i);', 'order[post[i]] = 100000 - post[i];', None),
    ('流程：挪出去的不带走排在后面的', TRANSLATOR, 'if (&queue != &late && (!late.empty() || nesting >= MOST_NESTING))', 'if (false)', None),
    ('流程：几种情况共用一段的只写头一种', TRANSLATOR, 'if (t.extra[j + 1] != t.extra[k + 1]) continue;', 'if (j != k) continue;', None),
    ('流程：汇合点的值不取来路给的', TRANSLATOR, 'if (phi.code == 16) code += "    v"', 'if (phi.code == 16 && phi.value % 3) code += "    v"', None),
]
BYTES = [
    ('坏字节：管线库剩下多少不查', WINDOWS, 'if (head.bytes - at < sizeof item) return E_INVALIDARG;', '', None),
    ('坏字节：管线库名字多长不查', WINDOWS, 'if (item.length > (head.bytes - at) / sizeof(WCHAR) || padded(item.length) > head.bytes - at) return E_INVALIDARG;', '', None),
    ('坏字节：管线库说的总长不查', WINDOWS, 'if (head.bytes < sizeof head || head.bytes > size) return E_INVALIDARG;', 'if (head.bytes < sizeof head) return E_INVALIDARG;', None),
    ('坏字节：管线库条数写少了不查', WINDOWS, 'return at == head.bytes ? S_OK : E_INVALIDARG;', 'return S_OK;', None),
    ('坏字节：管线库找名字只看头一格', WINDOWS, 'slots[at & (slot_count - 1)]; at++) {', 'slots[at & (slot_count - 1)] && at == (UINT)key; at++) {', None),
    ('坏字节：管线库长大了不重排', WINDOWS, 'for (UINT i = 0; i < count; i++) place(i);', '', None),
    ('坏字节：根签名的范围在不在里头不查', WINDOWS, ' || !inside(dxbc::u32(part + at + 4), dxbc::u32(part + at), range_bytes)', '', None),
    ('坏字节：根签名的参数表不查', WINDOWS, 'if (!inside(table, params, 12) || ', 'if (', None),
    ('坏字节：根签名的采样器不查', WINDOWS, ' || !inside(samplers_at, samplers, sizeof(D3D12_STATIC_SAMPLER_DESC))) return', ') return', None),
    ('坏字节：根签名的总长不查', WINDOWS, 'if (whole < 32 || whole > size || ', 'if (', None),
]


def build(job):
    index, (name, file, old, new, _, whole), root = job
    place = os.path.join(root, str(index))
    shutil.copytree(SOURCE, place + "/d3d12")
    path = os.path.join(place, "d3d12", file)
    with open(path, encoding="utf-8") as f:
        text = f.read()
    if old and text.count(old) != 1:
        return f"找不到要弄坏的那句（{text.count(old)} 处）"
    with open(path, "w", encoding="utf-8") as f:
        f.write(text.replace(old, new) if old else text)
    if whole == 2:
        return None  # flow.sh 自己编
    if whole == 3:
        made = subprocess.run(["nice", HERE + "/bytes.sh", place + "/out", place + "/d3d12"], capture_output=True, text=True, env={**os.environ, "KEAINIE_BUILD_ONLY": "1"})
        return "编不过：" + "".join(l for l in (made.stdout + made.stderr).splitlines(True) if "error" in l)[:300] if made.returncode else None
    order = [HERE + "/mac.sh", place + "/out", place + "/d3d12"] if whole else [HERE + "/native.sh", place + "/d3d12", place]
    made = subprocess.run(["nice"] + order, capture_output=True, text=True, env={**os.environ, "KEAINIE_BUILD_ONLY": "1"})
    return "编不过：" + "".join(l for l in (made.stdout + made.stderr).splitlines(True) if "error" in l)[:300] if made.returncode else None


def main():
    want = sys.argv[1] if len(sys.argv) > 1 else ""
    if want == "--find":  # 只看每一处要弄坏的那句还在不在，一秒完：改了代码先跑它，免得哪处悄悄没了
        lost = [c[0] for part in (CASES, WHOLE, FLOW, BYTES) for c in part if open(f"{SOURCE}/{c[1]}", encoding="utf-8").read().count(c[2]) != 1]
        print("找不到的：" + "、".join(lost) if lost else "都在")
        return 1 if lost else 0
    cases = [(*c, whole) for whole, part in enumerate((CASES, WHOLE, FLOW, BYTES)) for c in part if want in c[0]]
    # 每一组头一个什么都不弄坏：好的自己都没过，后面的「抓到」就不算数
    cases = [("没弄坏的", MAC, "", "", "", whole) for whole in range(4) if any(c[5] == whole for c in cases)] + cases
    bad = 0
    with open(HERE + "/answers/windows-2025.tsv", encoding="utf-8") as f:
        answers = set(f.read().split("\n"))
    with tempfile.TemporaryDirectory() as root:
        with concurrent.futures.ThreadPoolExecutor(6) as pool:
            built = list(pool.map(build, ((i, c, root) for i, c in enumerate(cases))))
        for index, (name, file, *_, excuse, whole) in enumerate(cases):  # 跑的时候一次一个：显卡只有一块
            if built[index]:
                print("？", name, built[index])
                bad += 1
                continue
            if whole == 2:
                ran = subprocess.run([HERE + "/../shader-corpus/flow.sh", "60", "7", f"{root}/{index}/d3d12", f"{root}/{index}/flow"], capture_output=True, text=True, timeout=600)
                said = [l for l in ran.stdout.split("\n") if "：种子" in l and "不一样 0，翻不了 0" not in l] or ([ran.stderr[-200:]] if ran.returncode else [])
            elif whole == 3:
                ran = subprocess.run([f"{root}/{index}/out/bytes", "60000"], capture_output=True, text=True, timeout=300, env={**os.environ, "ASAN_OPTIONS": "symbolize=0:max_allocation_size_mb=64", "UBSAN_OPTIONS": "symbolize=0:halt_on_error=1"})
                said = [l for l in (ran.stdout + ran.stderr).split("\n") if "ERROR: AddressSanitizer" in l or "runtime error" in l or "不" in l] or ([ran.stderr[-200:]] if ran.returncode else [])
            elif whole:
                ran = subprocess.run([HERE + "/mac.sh", f"{root}/{index}/out", f"{root}/{index}/d3d12"], capture_output=True, text=True, timeout=300, env={**os.environ, "KEAINIE_RUN_ONLY": "1"})
                said = [l[2:] for l in ran.stdout.split("\n") if l.startswith("> ")] + [l for l in ran.stdout.split("\n") if l.startswith("answers/gaps.tsv ")] or ([ran.stdout[-200:]] if ran.returncode else [])
                if not said and not excuse and file == TRANSLATOR:  # 错得很少的（一条线程自己的先后），整套跑一遍不一定露：last_own_turns 单独反复跑
                    again = subprocess.run([f"{root}/{index}/out/probe", "--turns", "40"], capture_output=True, text=True, timeout=300, env={**os.environ, "KEAINIE_D3D12_SHADER_STORE": ""})
                    said = [l for l in again.stdout.split("\n") if l and l not in answers]
            else:
                ran = subprocess.run([f"{root}/{index}/native"], capture_output=True, text=True, timeout=60, env={**os.environ, "KEAINIE_D3D12_SHADER_STORE": "", "MTL_DEBUG_LAYER": "1"})
                said = [l for l in (ran.stdout + ran.stderr).split("\n") if l.startswith("错") or "failed assertion" in l]
            if name == "没弄坏的":
                if said:
                    print("没弄坏的自己就没过，先修：", *said[:5], sep="\n    ")
                    return 1
                continue
            if said:
                print("抓到  ", name, "|", said[0][:110])
            elif excuse:
                print("留着  ", name, "|", excuse)
            else:
                print("没抓到", name)
                bad += 1
    count = sum(c[0] != "没弄坏的" for c in cases)
    print(f"{count - bad} / {count}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
