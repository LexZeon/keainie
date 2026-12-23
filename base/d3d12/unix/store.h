// SPDX-License-Identifier: MIT
// 编好的着色器自己存盘（v5-71）。gpu.mm 包含它。
//
// 凭什么：系统按源码给每个程序存着编好的着色器，存满（影之刃零那份约 4 GB）就不再收。没收进去的，每次开程序都从头编：第 51 局里
// 编了 100 毫秒以上的着色器，九成是上一局也编过的；进关卡、过检查点的停顿就在等它们。小程序量过：400 个计算管线从源码编 123.6 秒，
// 存成档案再读回来 0.1 秒。全是公开接口：MTLBinaryArchive 存出来的文件能当库读（newLibraryWithURL），也能当建管线时的现成答案
// （binaryArchives）。
//
// 存在哪：<缓存文件夹>/Keainie/shaders/keainie <系统版本号> <显卡>/。一格两个文件：<名字>.metalarchive 是档案，<名字>.txt 是目录（头一行：
// 档案的文件名、字节数、摘要、是不是一口气预先建的那一批；以后一行一个函数「f 名字」或管线「p 摘要」）。目录最后写，先写临时文件再改名，所以只有写全了的才看得见。
// 名字：函数叫 k<源码和编译选项的摘要>，翻译器一改，摘要就变，旧的自然用不上。管线的摘要是函数的名字加上描述里各项；漏了一项也不会用错：
// 档案对不上时系统答没有，照常现编。
//
// 翻译的结果也存（names-<翻译器的摘要>.bin，一个接一个往后加）：建管线时只要知道着色器用哪些资源、输入输出是什么，译文等真要编时才用。
// 第 53 局从启动到进关卡翻了 63811 次，620 秒线程时间。翻译器自己的源码一变，文件名就变，旧的删掉。
//
// 只收系统没接住的：编一个库花了 15 毫秒以上，说明系统的缓存里没有它。一共最多占 min(4 GB, 磁盘剩余的一成)；
// 开头超了就先丢最久没用过的。读坏了、对不上、存不进去，都只是退回现编。
//
// KEAINIE_D3D12_SHADER_STORE：换个文件夹；设成空的就关掉。
// 比对（tools/d3d12-probe/store.sh）用的：KEAINIE_D3D12_SHADER_STORE_MS 换那 15 毫秒（0 是全收），_LATE 换最多攒几秒，_MOST 上限再压到几兆。

struct StoreDigest { // 两路互不相干的 64 位，拼成 32 个十六进制字
    uint64_t a = 1469598103934665603ull, b = 0x9e3779b97f4a7c15ull;
    void add(const void *bytes, size_t size)
    {
        const uint8_t *at = (const uint8_t *)bytes;
        for (; size >= 8; at += 8, size -= 8) {
            uint64_t word;
            memcpy(&word, at, 8);
            mix(word);
        }
        uint64_t rest = size;
        for (size_t i = 0; i < size; i++) rest = rest << 8 | at[i];
        mix(rest);
    }
    void mix(uint64_t word)
    {
        a = (a ^ word) * 1099511628211ull, a ^= a >> 32;
        b = (b + word) * 0xff51afd7ed558ccdull, b ^= b >> 29;
    }
    void add(uint64_t word) { mix(word); }
    void add(const std::string &text) { add(text.data(), text.size()); }
    std::string text() const
    {
        char out[40];
        snprintf(out, sizeof out, "%016llx%016llx", (unsigned long long)a, (unsigned long long)b);
        return out;
    }
};

// 编译选项：指定 Metal 着色语言的版本（大版本 * 10 + 小版本），不用系统默认的最新版。
// 苹果的编译器每用到一种纹理类型都要付一笔固定开销，版本越新越贵：v5-45 量同一批游戏着色器，平均 3.1 版 198 毫秒、3.2 版 269、默认的 4.1 版 535
// keeps_nan：别的照样放开，只是不当作「没有 NaN、没有无穷」（Shader::keeps_nan）
static MTLCompileOptions *compile_options(unsigned version, bool keeps_nan)
{
    static NSMutableDictionary<NSNumber *, MTLCompileOptions *> *made;
    static std::mutex lock;
    std::lock_guard<std::mutex> hold(lock);
    if (!made) made = [NSMutableDictionary new];
    NSNumber *which = @(version * 2 + keeps_nan);
    MTLCompileOptions *options = made[which];
    if (!options) {
        options = [MTLCompileOptions new];
        options.languageVersion = (MTLLanguageVersion)(((version / 10) << 16) | (version % 10));
        if (keeps_nan) options.mathMode = MTLMathModeRelaxed;
        made[which] = options;
    }
    return options;
}

// 存盘用的名字。一个档案里入口不能重名，所以编之前把 keainie_main 换成它
static std::string entry_name(const std::string &source, unsigned version, bool keeps_nan)
{
    MTLCompileOptions *o = compile_options(version, keeps_nan);
    StoreDigest d;
    d.add(source);
    for (NSUInteger v : { (NSUInteger)o.languageVersion, (NSUInteger)o.mathMode, (NSUInteger)o.mathFloatingPointFunctions, (NSUInteger)o.preserveInvariance, (NSUInteger)o.optimizationLevel }) d.add((uint64_t)v);
    return "k" + d.text();
}
static NSString *with_entry(const std::string &source, const std::string &entry)
{
    return [@(source.c_str()) stringByReplacingOccurrencesOfString:@"keainie_main" withString:@(entry.c_str())];
}

struct StoreShelf { // 存好的一格
    std::string index, archive_file;
    bool rush = false; // 程序一口气预先建的那一批（later_rush）
    uint64_t bytes = 0;
    std::string digest;
    std::once_flag once;
    id<MTLLibrary> library = nil;
    id<MTLBinaryArchive> archive = nil;
    std::set<std::string> functions, pipelines;
    std::atomic<bool> used{ false }; // 这一次开起来以后用过
};
struct StoreDraft { // 正在装的一格；同一时候只有一条线程拿着。只存一次盘，存完就放掉
    id<MTLBinaryArchive> archive = nil;
    std::vector<std::string> functions, pipelines;
    CFAbsoluteTime since = 0; // 头一条是几时装的
    bool rush = false;
};
struct StoreKey { // 着色器字节的摘要（compiled_shader 算的）
    uint64_t a, b, size;
    bool operator==(const StoreKey &o) const { return a == o.a && b == o.b && size == o.size; }
};
struct StoreKeyHash {
    size_t operator()(const StoreKey &k) const { return (size_t)(k.a ^ k.b); }
};
struct StoreName { // 翻译结果文件里一条的头；后面紧跟 bytes 个字节
    uint32_t magic, bytes;
    StoreKey key;
    uint64_t digest;
};
static const uint32_t STORE_MAGIC = 0x314e534bu; // KSN1
static const uint64_t STORE_NAMES_MOST = 256u << 20;
static const size_t STORE_FULL = 64;          // 一格装几条管线
static const int STORE_TRIES = 3;             // 连着几格存不成就不再存（磁盘满了这些）

static struct Store {
    std::mutex lock;
    std::string folder; // 空的：关着
    std::unordered_map<std::string, std::shared_ptr<StoreShelf>> functions, pipelines;
    std::vector<std::shared_ptr<StoreDraft>> drafts; // 没人拿着的
    std::unordered_set<std::string> added; // 这一次开起来以后装过的管线：放掉再建的不装两遍
    uint64_t used = 0, rushed = 0, limit = 0; // rushed：used 里一口气预先建的那一批占的
    int failed = 0, waiting = 0; // 连着几格没存成；装好了、排着等写盘的有几格
    double slow = 15; // 编了这么多毫秒以上的才存
    double late = 5;  // 一格最多攒几秒就要存：程序退出时不补存（底座收尾直接 _exit，大游戏常被强行停掉），最后几秒里编的下回重编
    dispatch_queue_t writer;
    NSData *names = nil; // 翻译结果的文件，开头映射进来
    std::unordered_map<StoreKey, size_t, StoreKeyHash> name_at; // 摘要 → 那一条的头在第几个字节。开头填好，以后只读
    int names_file = -1;
    std::atomic<uint64_t> names_size{ 0 };
    std::unordered_set<StoreKey, StoreKeyHash> name_added; // 这一次开起来以后加进文件的（lock 管）：一个着色器翻两回只写一回
} store;

static bool store_digest_file(const std::string &path, uint64_t &bytes, std::string &digest)
{
    NSData *data = [NSData dataWithContentsOfFile:@(path.c_str()) options:NSDataReadingMappedAlways error:nil];
    if (!data) return false;
    StoreDigest d;
    d.add(data.bytes, data.length);
    bytes = data.length, digest = d.text();
    return true;
}

static void store_open_names(NSString *folder)
{
    NSString *mine = @"names-" KEAINIE_TRANSLATOR ".bin";
    NSFileManager *files = NSFileManager.defaultManager;
    NSString *path = [folder stringByAppendingPathComponent:mine];
    struct stat now;
    for (NSString *name in [files contentsOfDirectoryAtPath:folder error:nil]) { // 别的翻译器的：一星期没人用才删，更新前后的两份可能正轮着开
        NSString *other = [folder stringByAppendingPathComponent:name];
        if ([name hasPrefix:@"names-"] && ![name isEqualToString:mine] && !stat(other.fileSystemRepresentation, &now) && time(nullptr) - now.st_mtimespec.tv_sec > 7 * 86400) unlink(other.fileSystemRepresentation);
    }
    if (!stat(path.fileSystemRepresentation, &now) && (uint64_t)now.st_size > STORE_NAMES_MOST) unlink(path.fileSystemRepresentation); // 满了：重新攒，新装的程序才存得进
    utimes(path.fileSystemRepresentation, nullptr);
    store.names_file = open(path.fileSystemRepresentation, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    store.names = [NSData dataWithContentsOfFile:path options:NSDataReadingMappedAlways error:nil];
    const uint8_t *all = (const uint8_t *)store.names.bytes;
    const size_t size = store.names.length;
    for (size_t at = 0; at + sizeof(StoreName) <= size;) {
        StoreName head;
        memcpy(&head, all + at, sizeof head);
        StoreDigest d;
        if (head.magic == STORE_MAGIC && head.bytes <= MIN(size - at - sizeof head, (size_t)1 << 20)) d.add(all + at + sizeof head, head.bytes);
        if (d.a != head.digest || head.magic != STORE_MAGIC) { // 坏了的、写了一半就被停掉的（后面可能又接着写了）：一个字节一个字节地找下一条
            const void *next = memmem(all + at + 1, size - at - 1, &STORE_MAGIC, sizeof STORE_MAGIC);
            if (!next) break;
            at = (size_t)((const uint8_t *)next - all);
            continue;
        }
        store.name_at[head.key] = at;
        at += sizeof head + head.bytes;
    }
    store.names_size = size;
}
static void store_drop(NSString *folder) // 删掉以前存的一整个文件夹。只删认得出是自己写的，删完空了才删文件夹：存在哪可以换，那儿也许有用户自己的东西
{
    NSFileManager *files = NSFileManager.defaultManager;
    for (NSString *name in [files contentsOfDirectoryAtPath:folder error:nil]) {
        const bool names = [name hasPrefix:@"names-"] && [name.pathExtension isEqualToString:@"bin"] && name.length == 26;
        const bool shelf = [@[ @"txt", @"metalarchive", @"part" ] containsObject:name.pathExtension] && [[NSUUID alloc] initWithUUIDString:name.stringByDeletingPathExtension];
        if (names || shelf) unlink([folder stringByAppendingPathComponent:name].fileSystemRepresentation);
    }
    rmdir(folder.fileSystemRepresentation);
}
static void store_open(void) // 头一次用到时：看一遍文件夹，把目录读进来
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *asked = getenv("KEAINIE_D3D12_SHADER_STORE"), *slow = getenv("KEAINIE_D3D12_SHADER_STORE_MS"), *late = getenv("KEAINIE_D3D12_SHADER_STORE_LATE"), *most = getenv("KEAINIE_D3D12_SHADER_STORE_MOST");
        if (asked && !*asked) return;
        if (getenv("KEAINIE_D3D12_FRESH_SHADERS")) return; // 量「第一次用」的，不许有现成的
        if (const char *check = getenv("MTL_SHADER_VALIDATION"); check && *check && strcmp(check, "0")) return; // 开着苹果的着色器检查时，系统读平常存的档案会崩（量过）
        if (slow && *slow) store.slow = atof(slow);
        if (late && *late) store.late = atof(late);
        NSString *top = asked ? @(asked) : [NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, YES).firstObject stringByAppendingPathComponent:@"Keainie/shaders"];
        if (!top) return;
        char build[64] = "";
        size_t size = sizeof build;
        sysctlbyname("kern.osversion", build, &size, NULL, 0);
        NSString *folder = [top stringByAppendingPathComponent:[NSString stringWithFormat:@"keainie %s %@", build, device().name]];
        NSFileManager *files = NSFileManager.defaultManager;
        for (NSString *other in [files contentsOfDirectoryAtPath:top error:nil]) // 系统升过级、换过显卡：以前的都用不上了
            if ([other hasPrefix:@"keainie "] && ![other isEqualToString:folder.lastPathComponent]) store_drop([top stringByAppendingPathComponent:other]);
        if (![files createDirectoryAtPath:folder withIntermediateDirectories:YES attributes:nil error:nil]) return;
        struct Found { std::shared_ptr<StoreShelf> shelf; double when; };
        std::vector<Found> found;
        std::set<std::string> wanted;
        NSArray<NSString *> *names = [files contentsOfDirectoryAtPath:folder error:nil];
        for (NSString *name in names) {
            if (![name.pathExtension isEqualToString:@"txt"]) continue;
            std::string path = [folder stringByAppendingPathComponent:name].UTF8String;
            NSString *text = [NSString stringWithContentsOfFile:@(path.c_str()) encoding:NSUTF8StringEncoding error:nil];
            NSArray<NSString *> *lines = [text componentsSeparatedByString:@"\n"], *head = [lines.firstObject componentsSeparatedByString:@" "];
            if (head.count != 5 || ![head[0] isEqualToString:@"keainie2"] || [head[1] containsString:@"/"] || ![lines.lastObject isEqualToString:@"end"]) continue;
            auto shelf = std::make_shared<StoreShelf>();
            shelf->index = path;
            shelf->archive_file = [folder stringByAppendingPathComponent:head[1]].UTF8String;
            shelf->bytes = strtoull(head[2].UTF8String, nullptr, 10);
            shelf->digest = head[3].UTF8String;
            shelf->rush = [head[4] isEqualToString:@"1"];
            struct stat now, seen;
            if (stat(shelf->archive_file.c_str(), &now) || (uint64_t)now.st_size != shelf->bytes || stat(path.c_str(), &seen)) { // 目录写全了、档案对不上：坏了，留着没用
                unlink(path.c_str()), unlink(shelf->archive_file.c_str());
                continue;
            }
            for (NSString *line in lines) {
                if ([line hasPrefix:@"f "]) shelf->functions.insert([line substringFromIndex:2].UTF8String);
                else if ([line hasPrefix:@"p "]) shelf->pipelines.insert([line substringFromIndex:2].UTF8String);
            }
            wanted.insert(name.UTF8String), wanted.insert(head[1].UTF8String);
            found.push_back({ shelf, (double)seen.st_mtimespec.tv_sec });
        }
        for (NSString *name in names) { // 写了一半的、对不上目录的。别的程序可能正在写：一小时以上的才清
            struct stat now;
            NSString *path = [folder stringByAppendingPathComponent:name];
            if (!wanted.count(name.UTF8String) && ![name hasPrefix:@"names-"] && !stat(path.fileSystemRepresentation, &now) && time(nullptr) - now.st_mtimespec.tv_sec > 3600) [files removeItemAtPath:path error:nil];
        }
        uint64_t used = 0;
        for (const Found &one : found) used += one.shelf->bytes;
        NSNumber *room = nil;
        [[NSURL fileURLWithPath:folder] getResourceValue:&room forKey:NSURLVolumeAvailableCapacityKey error:nil];
        uint64_t limit = MIN((uint64_t)4 << 30, (used + room.unsignedLongLongValue) / 10);
        if (most && *most) limit = MIN(limit, strtoull(most, nullptr, 10) << 20);
        std::sort(found.begin(), found.end(), [](const Found &x, const Found &y) { return x.when > y.when; }); // 最近用过的在前
        for (const bool full = used > limit; full && used > limit / 4 * 3 && !found.empty();) { // 超了就腾到四分之三，免得每次开都差一点点
            const auto &shelf = found.back().shelf;
            unlink(shelf->index.c_str()), unlink(shelf->archive_file.c_str());
            used -= shelf->bytes;
            found.pop_back();
        }
        // 预建的那批最多占一半（store_take），占满了总数却没满的，上面不会腾：以后哪一局预建的都存不进，每局重编。单独再腾一回
        // （翻译器一换着色语言版本，旧的全用不上了，就卡在这里，v5-90）
        uint64_t rushed = 0;
        for (const Found &one : found) rushed += one.shelf->rush ? one.shelf->bytes : 0;
        if (rushed >= limit / 2)
            for (size_t i = found.size(); i-- > 0 && rushed > limit / 8 * 3;) {
                const auto shelf = found[i].shelf;
                if (!shelf->rush) continue;
                unlink(shelf->index.c_str()), unlink(shelf->archive_file.c_str());
                used -= shelf->bytes, rushed -= shelf->bytes;
                found.erase(found.begin() + (long)i);
            }
        store_open_names(folder);
        std::lock_guard<std::mutex> hold(store.lock);
        store.rushed = rushed;
        for (const Found &one : found) {
            for (const std::string &name : one.shelf->functions) store.functions.emplace(name, one.shelf);
            for (const std::string &name : one.shelf->pipelines) store.pipelines.emplace(name, one.shelf);
        }
        store.used = used, store.limit = limit;
        store.writer = dispatch_queue_create("keainie-d3d12-store", dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0));
        store.folder = folder.UTF8String;
    });
}
static bool store_on(void)
{
    store_open();
    return !store.folder.empty() && !control_fresh.load(std::memory_order_relaxed);
}

static bool store_ready(StoreShelf &shelf) // 打开这一格：先核对摘要。坏了的以后都答没有
{
    std::call_once(shelf.once, [&] {
        uint64_t bytes = 0;
        std::string digest;
        if (!store_digest_file(shelf.archive_file, bytes, digest) || bytes != shelf.bytes || digest != shelf.digest) {
            unlink(shelf.index.c_str()), unlink(shelf.archive_file.c_str());
            return;
        }
        NSURL *file = [NSURL fileURLWithPath:@(shelf.archive_file.c_str())];
        MTLBinaryArchiveDescriptor *desc = [MTLBinaryArchiveDescriptor new];
        desc.url = file;
        id<MTLLibrary> library = [device() newLibraryWithURL:file error:nil];
        id<MTLBinaryArchive> archive = library ? [device() newBinaryArchiveWithDescriptor:desc error:nil] : nil;
        if (!archive) return;
        shelf.library = library, shelf.archive = archive;
    });
    return shelf.archive != nil;
}
static std::shared_ptr<StoreShelf> store_find(const std::unordered_map<std::string, std::shared_ptr<StoreShelf>> &where, const std::string &name)
{
    std::shared_ptr<StoreShelf> shelf;
    {
        std::lock_guard<std::mutex> hold(store.lock);
        auto at = where.find(name);
        if (at != where.end()) shelf = at->second;
    }
    if (!shelf || !store_ready(*shelf)) return nullptr;
    if (!shelf->used.exchange(true)) utimes(shelf->index.c_str(), nullptr); // 刚用过：满了先丢别的
    return shelf;
}
static id<MTLFunction> store_function(const std::string &name) // 存着的函数；没有答 nil
{
    if (name.empty() || !store_on()) return nil;
    auto shelf = store_find(store.functions, name);
    return shelf ? [shelf->library newFunctionWithName:@(name.c_str())] : nil;
}

// 翻译的结果写成一串字节、读回来。译文（msl）不存。
// 四个结构里加了东西，这里的个数就对不上，编不过：store_pack、store_unpack 都要跟着加，再来改这里。
// 外壳、域着色器那十项（constants、points_in 到 structs）不存：它们只翻成函数、拼进别的入口，那条路不走这里
[[maybe_unused]] static void store_fields(const kdxil::Shader &s, const kdxil::Resource &r, const kdxil::Element &e, const kdxil::HeapView &h)
{
    [[maybe_unused]] const auto &[s1, s2, s3, s4, s5, s6, s7, s8, s9, s10, s11, s12, s13, s14, s15, s16, s17, s18, s19, s20, s21, s22, s23, s24, s25, s26, s27, s28, s29, s30, s31, s32, s33, s34, s35, s36, s37] = s;
    [[maybe_unused]] const auto &[r1, r2, r3, r4, r5, r6, r7, r8, r9, r10, r11, r12, r13, r14, r15, r16, r17, r18] = r;
    [[maybe_unused]] const auto &[e1, e2, e3, e4, e5, e6, e7, e8, e9, e10] = e;
    [[maybe_unused]] const auto &[h1, h2] = h;
}
struct StorePacker {
    std::string out;
    void operator()(uint64_t v)
    {
        for (; v >= 128; v >>= 7) out += (char)(v | 128);
        out += (char)v;
    }
    void operator()(const std::string &text) { (*this)((uint64_t)text.size()), out += text; }
};
struct StoreUnpacker {
    const uint8_t *at, *end;
    bool bad = false;
    uint64_t number()
    {
        uint64_t v = 0;
        for (unsigned shift = 0; shift < 64; shift += 7) {
            if (at == end) break;
            const uint8_t piece = *at++;
            v |= (uint64_t)(piece & 127) << shift;
            if (piece < 128) return v;
        }
        bad = true;
        return 0;
    }
    template <class T> void operator()(T &v) { v = (T)number(); }
    void operator()(std::string &text)
    {
        const uint64_t size = number();
        if (size > (uint64_t)(end - at)) {
            bad = true;
            return;
        }
        text.assign((const char *)at, (size_t)size), at += size;
    }
    template <class T> void list(std::vector<T> &items)
    {
        const uint64_t count = number();
        if (count > (uint64_t)(end - at)) bad = true; // 一项至少一个字节
        else items.resize((size_t)count);
    }
};
template <class F, class E> static void store_element(F &f, E &e)
{
    f(e.id), f(e.semantic), f(e.component_type), f(e.system_value), f(e.interpolation), f(e.rows), f(e.columns), f(e.start_row), f(e.start_column);
}
template <class F, class R> static void store_resource(F &f, R &r)
{
    f(r.cls), f(r.id), f(r.space), f(r.lower), f(r.count), f(r.shape), f(r.element), f(r.stride), f(r.buffer), f(r.slot), f(r.picked), f(r.heap), f(r.depth), f(r.part), f(r.counter), f(r.shared);
}
template <class F, class S> static void store_rest(F &f, S &s)
{
    f(s.stage), f(s.major), f(s.minor), f(s.entry), f(s.threads[0]), f(s.threads[1]), f(s.threads[2]), f(s.msl_version), f(s.keeps_nan), f(s.early), f(s.gs_input), f(s.gs_max_vertices);
    f(s.writes), f(s.commutes), f(s.gs_topology), f(s.gs_instances), f(s.as_function), f(s.layer_from), f(s.view_from), f(s.name_space), f(s.facts);
}
static std::string store_pack(const kdxil::Shader &s, const std::string &entry)
{
    StorePacker f;
    f(entry);
    store_rest(f, s);
    for (const auto *list : { &s.inputs, &s.outputs }) {
        f((uint64_t)list->size());
        for (const kdxil::Element &e : *list) {
            store_element(f, e);
            f((uint64_t)e.indices.size());
            for (unsigned one : e.indices) f(one);
        }
    }
    f((uint64_t)s.resources.size());
    for (const kdxil::Resource &r : s.resources) {
        store_resource(f, r), f((uint64_t)(r.more + 1)), f((uint64_t)r.facts.size());
        for (const kdxil::Fact &one : r.facts) f((uint64_t)one.kind), f(one.place);
    }
    for (const auto *list : { &s.missing, &s.params, &s.notes }) {
        f((uint64_t)list->size());
        for (const std::string &one : *list) f(one);
    }
    f((uint64_t)s.heap_views.size());
    for (const kdxil::HeapView &h : s.heap_views) f(h.slot), f(h.samplers);
    return f.out;
}
static bool store_unpack(const uint8_t *at, size_t size, kdxil::Shader &s, std::string &entry)
{
    StoreUnpacker f = { at, at + size };
    f(entry);
    store_rest(f, s);
    for (auto *list : { &s.inputs, &s.outputs }) {
        f.list(*list);
        for (kdxil::Element &e : *list) {
            store_element(f, e);
            f.list(e.indices);
            for (unsigned &one : e.indices) f(one);
        }
    }
    f.list(s.resources);
    for (kdxil::Resource &r : s.resources) {
        store_resource(f, r), r.more = (int)f.number() - 1;
        f.list(r.facts);
        for (kdxil::Fact &one : r.facts) one.kind = (kdxil::FactKind)f.number(), f(one.place);
    }
    for (auto *list : { &s.missing, &s.params, &s.notes }) {
        f.list(*list);
        for (std::string &one : *list) f(one);
    }
    f.list(s.heap_views);
    for (kdxil::HeapView &h : s.heap_views) f(h.slot), f(h.samplers);
    return !f.bad && f.at == f.end;
}
static bool store_translated(const StoreKey &key, kdxil::Shader &shader, std::string &entry) // 翻过的：读回来，答 true
{
    if (!store_on()) return false;
    auto found = store.name_at.find(key);
    if (found == store.name_at.end()) return false;
    StoreName head;
    const uint8_t *at = (const uint8_t *)store.names.bytes + found->second;
    memcpy(&head, at, sizeof head);
    kdxil::Shader read; // 摘要开头核对过了
    if (!store_unpack(at + sizeof head, head.bytes, read, entry)) return false;
    shader = std::move(read);
    return true;
}
static void store_translation(const StoreKey &key, const kdxil::Shader &shader, const std::string &entry)
{
    if (!store_on() || store.names_file < 0 || store.names_size > STORE_NAMES_MOST) return;
    {
        std::lock_guard<std::mutex> hold(store.lock);
        if (!store.name_added.insert(key).second) return;
    }
    const std::string body = store_pack(shader, entry);
    StoreDigest d;
    d.add(body);
    const StoreName head = { STORE_MAGIC, (uint32_t)body.size(), key, d.a };
    std::string whole((const char *)&head, sizeof head);
    whole += body;
    store.names_size += whole.size();
    if (write(store.names_file, whole.data(), whole.size()) < 0) store.names_size = STORE_NAMES_MOST + 1; // 一次写完，别的进程插不进来；写不进去就不再写
}

// 把装好的一格存到盘上，存成了这一次开着就能从里面拿。
// 一个档案只存一次：再存一次时，要是上回存完以后装的都是里面已经有的，系统答存不成（v5-71 量到，以前因此进了关卡就再也不存）
static void store_save(const StoreDraft &draft)
{
    if (draft.pipelines.empty()) return;
    const std::string name = NSUUID.UUID.UUIDString.UTF8String, base = store.folder + "/" + name, part = base + ".part";
    auto shelf = std::make_shared<StoreShelf>();
    shelf->index = base + ".txt", shelf->archive_file = base + ".metalarchive", shelf->rush = draft.rush;
    shelf->functions.insert(draft.functions.begin(), draft.functions.end()), shelf->pipelines.insert(draft.pipelines.begin(), draft.pipelines.end());
    NSError *failed = nil;
    bool fine = [draft.archive serializeToURL:[NSURL fileURLWithPath:@(part.c_str())] error:&failed] && store_digest_file(part, shelf->bytes, shelf->digest) &&
                !rename(part.c_str(), shelf->archive_file.c_str());
    if (fine) {
        std::string text = "keainie2 " + name + ".metalarchive " + std::to_string(shelf->bytes) + " " + shelf->digest + (draft.rush ? " 1\n" : " 0\n");
        for (const std::string &one : shelf->functions) text += "f " + one + "\n";
        for (const std::string &one : shelf->pipelines) text += "p " + one + "\n";
        text += "end";
        fine = [@(text.c_str()) writeToFile:@(shelf->index.c_str()) atomically:YES encoding:NSUTF8StringEncoding error:&failed];
    }
    if (!fine) {
        unlink(part.c_str()), unlink(shelf->archive_file.c_str());
        fprintf(stderr, "keainie-d3d12: 编好的着色器没存成：%s\n", failed.localizedDescription.UTF8String ?: strerror(errno));
    }
    std::lock_guard<std::mutex> hold(store.lock);
    store.failed = fine ? 0 : store.failed + 1;
    if (store.failed >= STORE_TRIES) store.limit = 0;
    if (!fine) return;
    store.used += shelf->bytes, store.rushed += shelf->rush ? shelf->bytes : 0;
    for (const std::string &one : shelf->functions) store.functions[one] = shelf;
    for (const std::string &one : shelf->pipelines) store.pipelines[one] = shelf;
}
static void store_later(void);
static void store_sweep(void) // 写盘的那条线程上：没人拿着的里，攒够了时间的存掉
{
    std::vector<std::shared_ptr<StoreDraft>> due;
    {
        std::lock_guard<std::mutex> hold(store.lock);
        const CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
        for (size_t i = 0; i < store.drafts.size();) {
            if (now - store.drafts[i]->since >= store.late) due.push_back(store.drafts[i]), store.drafts.erase(store.drafts.begin() + (long)i);
            else i++;
        }
        if (!store.drafts.empty()) store_later();
    }
    for (auto &one : due) store_save(*one);
}
static void store_later(void) // 过一会儿扫一次；已经约了就不再约。拿着 lock 调
{
    static bool planned;
    if (planned) return;
    planned = true;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(store.late * NSEC_PER_SEC)), store.writer, ^{
        @autoreleasepool {
            {
                std::lock_guard<std::mutex> hold(store.lock);
                planned = false;
            }
            store_sweep();
        }
    });
}
static bool store_rushing(void); // 程序正在一口气预先建一大堆管线（gpu.mm 的 later_rush）
static std::shared_ptr<StoreDraft> store_take(const std::string &key, bool rush) // 拿一格来装；关着、满了、这一条装过了答空
{
    std::lock_guard<std::mutex> hold(store.lock);
    if (store.waiting > 8 || store.used >= store.limit || (rush && store.rushed >= store.limit / 2) || !store.added.insert(key).second) return nullptr; // 写盘跟不上就先不收；预先建的大半这一局用不上，最多占一半
    for (size_t i = store.drafts.size(); i-- > 0;)
        if (store.drafts[i]->rush == rush) { // 两批不混在一格里：满了按格丢最久没用的，混着就每格都算刚用过
            auto draft = store.drafts[i];
            store.drafts.erase(store.drafts.begin() + (long)i);
            return draft;
        }
    auto draft = std::make_shared<StoreDraft>();
    draft->archive = [device() newBinaryArchiveWithDescriptor:[MTLBinaryArchiveDescriptor new] error:nil];
    draft->rush = rush;
    return draft->archive ? draft : nullptr;
}
static void store_give(std::shared_ptr<StoreDraft> draft) // 按值传：下面的 block 要自己拿一份（引用抓进去，等它跑时原来的已经没了）
{
    if (draft->pipelines.empty()) return; // 头一条就没装成：扔掉
    const CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
    if (!draft->since) draft->since = now;
    if (draft->pipelines.size() >= STORE_FULL || now - draft->since >= store.late) { // 一直有线程拿着的几格等不到扫，到时候就直接去存
        {
            std::lock_guard<std::mutex> hold(store.lock);
            store.waiting++;
        }
        dispatch_async(store.writer, ^{
            @autoreleasepool {
                store_save(*draft);
            }
            std::lock_guard<std::mutex> hold(store.lock);
            store.waiting--;
        });
        return;
    }
    std::lock_guard<std::mutex> hold(store.lock);
    store.drafts.push_back(draft);
    store_later();
}

// 有现成的管线就直接拿：fetch(那一格) 从库里取函数、只要现成的地去建，建不出答 nil（退回现编）
template <class Fetch>
static auto store_pipeline(const std::string &key, const char *what, Fetch fetch) -> decltype(fetch(std::declval<StoreShelf &>()))
{
    if (key.empty() || !store_on()) return nil;
    auto shelf = store_find(store.pipelines, key);
    auto state = shelf ? fetch(*shelf) : nil;
    if (FILE *log = CompileNote::file(); log && state) {
        std::lock_guard<std::mutex> hold(CompileNote::lock());
        fprintf(log, "取 %s %s\n", what, key.c_str());
        fflush(log);
    }
    return state;
}
// 建管线。key 是管线的摘要，names 是它用的函数的名字；keep：系统的缓存没接住这些函数，值得存。
// make(档案, 错误) 去建，档案是空的就平常地建；add(档案, 错误) 把它装进档案（装就是编，装完再拿它建，不会编两遍）
template <class Make, class Add>
static auto store_build(const std::string &key, const std::vector<std::string> &names, bool keep, Make make, Add add, NSError **failed) -> decltype(make(nil, failed))
{
    if (keep && store_on())
        if (auto draft = store_take(key, store_rushing())) {
            NSError *why = nil;
            decltype(make(nil, failed)) state = nil;
            if (add(draft->archive, &why)) {
                state = make(draft->archive, failed);
                draft->functions.insert(draft->functions.end(), names.begin(), names.end());
                draft->pipelines.push_back(key);
            }
            store_give(draft);
            if (state) return state;
        }
    return make(nil, failed);
}

static std::string store_render_key(MTLRenderPipelineDescriptor *desc, const std::string &first, const std::string &second, bool mesh)
{
    StoreDigest d;
    d.add(first), d.add(second), d.add((uint64_t)mesh);
    for (NSUInteger i = 0; i < 8; i++) {
        MTLRenderPipelineColorAttachmentDescriptor *c = desc.colorAttachments[i];
        for (NSUInteger v : { (NSUInteger)c.pixelFormat, (NSUInteger)c.blendingEnabled, (NSUInteger)c.writeMask, (NSUInteger)c.sourceRGBBlendFactor, (NSUInteger)c.destinationRGBBlendFactor,
                              (NSUInteger)c.rgbBlendOperation, (NSUInteger)c.sourceAlphaBlendFactor, (NSUInteger)c.destinationAlphaBlendFactor, (NSUInteger)c.alphaBlendOperation })
            d.add((uint64_t)v);
    }
    for (NSUInteger v : { (NSUInteger)desc.depthAttachmentPixelFormat, (NSUInteger)desc.stencilAttachmentPixelFormat, desc.rasterSampleCount, (NSUInteger)desc.alphaToCoverageEnabled,
                          (NSUInteger)desc.inputPrimitiveTopology, (NSUInteger)desc.rasterizationEnabled })
        d.add((uint64_t)v);
    if (MTLVertexDescriptor *layout = mesh ? nil : desc.vertexDescriptor)
        for (NSUInteger i = 0; i < 31; i++) {
            MTLVertexAttributeDescriptor *a = layout.attributes[i];
            MTLVertexBufferLayoutDescriptor *l = layout.layouts[i];
            for (NSUInteger v : { (NSUInteger)a.format, a.offset, a.bufferIndex, l.stride, (NSUInteger)l.stepFunction, l.stepRate }) d.add((uint64_t)v);
        }
    return d.text();
}
