# SPDX-License-Identifier: MIT
# -*- coding: utf-8 -*-
# 随机造一批老字节码（着色器模型 5.0）的计算程序，专门折腾流程：if、else、loop、switch 套着，到处 break、continue、ret、还有不写 break 往下落的。
# 每段自己解释着跑一遍当答案；翻成 Metal 着色语言以后换几个名字就是 C++（flow.h），用系统的 clang 编了在 CPU 上跑，两边逐格比。
# 不碰显卡：几百段几秒钟。编码依据公开的 D3D11.3 功能规格第 22 章和 fxc 的反汇编（/Fc /No /Lx）。
# 用法：flow.py <translate> <工作文件夹> <种子> <造几段> [配置，JSON]；配置：size 一段多少句、depth 套几层、ret 返回的机会、jump 跳走的机会、fall 往下落的机会、
#       arrays 用不用带下标的寄存器、free 循环的出口放在哪里不讲究。全对退出 0。由 flow.sh 调。
import collections, json, os, random, re, struct, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ALL = 0xFFFFFFFF
OPS = dict(mov=54, iadd=30, ilt=34, ige=33, ieq=32, ine=39, ult=79, movc=55, utof=86, add=0)
OPS.update({'and': 1, 'or': 60, 'xor': 87, 'not': 59})
JUMPS = {'ret': (62, 'retc', 63), 'break': (2, 'breakc', 3), 'continue': (7, 'continuec', 8)}
SPARE, MASKED, COUNT, LOOPS = 5, 6, 9, 10  # 寄存器：0～3 随便用，5 放条件，6 倒手，9 写到第几格，10 往后是各个循环的计数


# ---- 操作数：读的 ('r', 几号, [四个分量])、('one', 几号, 分量)、('four', [四个数])、('number', 数)、('thread',)、('array', [分量], (下标寄存器, 分量))；写的 ('r', 几号, 掩码)、('array', 掩码, 下标) ----
def one(register, part):
    return [0x0010000A | part << 4, register]


def read(o):
    swizzle = lambda parts: sum(p << 2 * i for i, p in enumerate(parts))
    if o[0] == 'r': return [0x00100006 | swizzle(o[2]) << 4, o[1]]
    if o[0] == 'one': return one(o[1], o[2])
    if o[0] == 'four': return [0x4002] + [v & ALL for v in o[1]]
    if o[0] == 'number': return [0x4001, o[1] & ALL]
    if o[0] == 'thread': return [0x00020006]
    return [0x04203006 | swizzle(o[1]) << 4, 0] + one(*o[2])


def write(o):
    return [0x00100002 | o[2] << 4, o[1]] if o[0] == 'r' else [0x04203002 | o[1] << 4, 0] + one(*o[2])


class Maker:
    def __init__(self, dice, config):
        self.dice, self.config, self.code, self.around = dice, config, [], []  # code：(名字, 字, 参数)；around：外面套着哪些循环、switch
        self.loops, self.left = 0, config.get('size', 60)

    def emit(self, name, number, words=(), flags=0, args=None):
        self.code.append((name, [number | flags << 11 | (1 + len(words)) << 24] + list(words), args))

    def op(self, name, to, *of):
        self.emit(name, OPS[name], write(to) + sum(map(read, of), []), args=(to, of))

    def test(self, name, number, of, nonzero):
        self.emit(name, number, read(of), 1 << 7 if nonzero else 0, (of, nonzero))

    def part(self):
        return ('one', self.dice.randrange(4), self.dice.randrange(4))

    def source(self):
        dice, how = self.dice, self.dice.random()
        parts = [dice.randrange(4) for _ in range(4)]
        if how < .7: return ('r', dice.randrange(4), parts)
        if how < .8 and self.config.get('arrays'):
            self.op('and', ('r', SPARE, 1), self.part(), ('number', 7))
            return ('array', parts, (SPARE, 0))
        if how < .85: return ('thread',)
        return ('four', [dice.choice([0, 1, 2, 3, 7, ALL, dice.randrange(1 << 32)]) for _ in range(4)])

    def target(self):
        return ('r', self.dice.randrange(4), self.dice.choice([1, 2, 4, 8, 3, 5, 12, 15, self.dice.randrange(1, 16)]))

    def condition(self):
        dice, how = self.dice, self.dice.random()
        nonzero = dice.random() < .5
        if how < .35: return self.part(), nonzero
        if how < .4: return ('number', dice.choice([0, 1, ALL])), nonzero
        part, to = dice.randrange(4), dice.choice([SPARE, dice.randrange(4)])
        self.op('and', ('r', SPARE, 2), self.part(), ('number', dice.choice([1, 3, 7])))
        self.op(dice.choice(['ilt', 'ieq', 'ine', 'ige']), ('r', to, 1 << part), ('one', SPARE, 1), ('number', dice.randrange(4)))
        if dice.random() < .3: self.op(dice.choice(['and', 'or']), ('r', to, 1 << part), ('one', to, part), self.part())
        return ('one', to, part), nonzero

    def note(self, of):  # 把一个数写进缓冲的下一格：走过哪里、那时候是多少，都留下来
        self.emit('store', 166, [0x0011E012, 0] + one(COUNT, 0) + one(of[1], of[2]), args=of)
        self.op('iadd', ('r', COUNT, 1), ('one', COUNT, 0), ('number', 4))

    def plain(self):
        dice, how = self.dice, self.dice.random()
        if how < .35: self.op('mov', self.target(), self.source())
        elif how < .55: self.op('iadd', self.target(), self.source(), self.source())
        elif how < .65: self.op(dice.choice(['ilt', 'ieq', 'ult', 'ine']), self.target(), self.source(), self.source())
        elif how < .72: self.op(dice.choice(['and', 'or', 'xor']), self.target(), self.source(), self.source())
        elif how < .76: self.op('not', self.target(), self.source())
        elif how < .82: self.op('movc', self.target(), self.source(), self.source(), self.source())
        elif how < .9:
            self.op('and', ('r', MASKED, 15), self.source(), ('four', [1023] * 4))
            self.op('utof', ('r', MASKED, 15), ('r', MASKED, [0, 1, 2, 3]))
            self.op('add', self.target(), ('r', MASKED, [dice.randrange(4) for _ in range(4)]), ('four', [0x3F000000] * 4))
        elif how < .94 and self.config.get('arrays'):
            of = self.source()
            self.op('and', ('r', SPARE, 1), self.part(), ('number', 7))
            self.op('mov', ('array', dice.randrange(1, 16), (SPARE, 0)), of if of[0] != 'array' else ('thread',))
        else: self.note(self.part())

    def some(self, depth, count):
        for _ in range(count):
            if self.left > 0:
                self.left -= 1
                self.statement(depth)

    def leave(self):  # 走掉：答后面的还到不到得了
        dice = self.dice
        ways = ['ret'] * (dice.random() < self.config.get('ret', .3)) + ['break'] * 2 * bool(self.around) + ['continue'] * ('loop' in self.around)
        if not ways: return True
        way = dice.choice(ways)
        number, maybe, maybe_number = JUMPS[way]
        if dice.random() < .35:
            self.test(maybe, maybe_number, *self.condition())
            return True
        self.emit(way, number)
        return False

    def statement(self, depth):
        dice, how, jump = self.dice, self.dice.random(), self.config.get('jump', .3)
        if depth >= self.config.get('depth', 4) or how < .45: return self.plain()
        if how < .65:
            self.test('if', 31, *self.condition())
            self.some(depth + 1, dice.randrange(4))
            if dice.random() < jump and not self.leave() and dice.random() < .2: self.some(depth + 1, dice.randrange(1, 3))
            if dice.random() < .5:
                self.emit('else', 18)
                self.some(depth + 1, dice.randrange(4))
                if dice.random() < jump * .6: self.leave()
            return self.emit('endif', 21)
        if how < .8 and self.loops < 8: return self.loop(depth)
        if how < .95: return self.pick(depth)
        self.leave() if depth else self.plain()

    def loop(self, depth):
        dice, rounds = self.dice, self.dice.randrange(1, 5)
        at, part = LOOPS + self.loops // 4, self.loops % 4
        self.loops += 1
        def count():  # 数一圈，够了没有写进 r5.z
            self.op('iadd', ('r', at, 1 << part), ('one', at, part), ('number', 1))
            self.op('ilt', ('r', SPARE, 4), ('number', rounds), ('one', at, part))
        full = ('one', SPARE, 2)
        self.op('mov', ('r', at, 1 << part), ('number', 0))
        self.emit('loop', 48)
        self.around.append('loop')
        way = dice.random()
        if dice.random() < self.config.get('free', 0):  # 出口在中间、在末尾、只有返回、写成「没完就接着转，不然走」
            self.some(depth + 1, dice.randrange(4))
            count()
            if way < .4: self.test('breakc', 3, full, True)
            elif way < .55 and self.config.get('ret', .3) and 'switch' not in self.around: self.test('retc', 63, full, True)
            elif way < .75:
                self.test('continuec', 8, full, False)
                self.some(depth + 1, dice.randrange(2))
                self.emit('break', 2)
            else:
                self.test('if', 31, full, False)
                self.some(depth + 1, dice.randrange(3))
                self.emit('else', 18)
                self.some(depth + 1, dice.randrange(3))
                self.emit('break', 2)
                self.emit('endif', 21)
            if dice.random() < .5: self.some(depth + 1, dice.randrange(1, 4))
        else:
            count()
            if way < .7: self.test('breakc', 3, full, True)
            else:
                self.test('if', 31, full, True)
                self.some(depth + 1, dice.randrange(3))
                self.emit('break', 2)
                self.emit('endif', 21)
            self.some(depth + 1, dice.randrange(1, 6))
            if dice.random() < .1: self.leave()
        self.emit('endloop', 22)
        self.around.pop()

    def pick(self, depth):
        dice, of = self.dice, self.part()
        if dice.random() < .9:
            self.op('and', ('r', SPARE, 8), of, ('number', dice.choice([1, 3, 3, 7])))
            of = ('one', SPARE, 3)
        self.emit('switch', 76, read(of), args=of)
        self.around.append('switch')
        values = list(range(6)) + ([ALL, 0x80000000, 0x7FFFFFFF] if dice.random() < .2 else [])
        dice.shuffle(values)
        labels = values[:dice.randrange(0 if dice.random() < .1 else 1, 5)]
        if dice.random() < .75: labels.insert(dice.randrange(len(labels) + 1), None)
        for i, label in enumerate(labels):
            more = i + 1 < len(labels)
            if label is None: self.emit('default', 10)
            else: self.emit('case', 6, [0x4001, label], args=label)
            if more and dice.random() < .25: continue  # 和下一种共用一段
            self.some(depth + 1, dice.randrange(4))
            if more and dice.random() < self.config.get('fall', 0): continue  # 不写 break 就往下落（只有 D3D10 许）
            if dice.random() >= .15 or self.leave(): self.emit('break', 2)
            if dice.random() < .05: self.some(depth + 1, 1)
        self.emit('endswitch', 23)
        self.around.pop()

    def make(self):
        self.op('mov', ('r', 0, 15), ('thread',))
        for k in range(1, 4): self.op('mov', ('r', k, 15), ('four', [self.dice.randrange(8) for _ in range(4)]))
        self.op('mov', ('r', COUNT, 1), ('number', 0))
        self.op('mov', ('r', SPARE, 15), ('number', 0))
        if self.config.get('arrays'):
            for k in range(8): self.emit('fill', 54, [0x002030F2, 0, k, 0x4002, k, k + 1, k * 3, 5], args=(k, [k, k + 1, k * 3, 5]))
        while self.left > 0:
            self.left -= 1
            self.statement(0)
        for k in range(16): self.note(('one', k // 4, k % 4))
        self.emit('ret', 62)
        return self.code


def container(code, arrays):  # DXBC 容器：空的输入、输出签名，一段 SHEX
    words = [0x0100086A, 0x0300009D, 0x0011E000, 0, 0x0200005F, 0x00020012, 0x02000068, 14] + ([0x04000069, 0, 8, 4] if arrays else []) + [0x0400009B, 1, 1, 1]
    words += sum((w for _, w, _ in code), [])
    empty = struct.pack('<2I', 0, 8)
    parts = [(b'ISGN', empty), (b'OSGN', empty), (b'SHEX', struct.pack('<%dI' % (len(words) + 2), 0x00050050, len(words) + 2, *words))]
    at, offsets, body = 32 + 4 * len(parts), [], b''
    for name, data in parts:
        offsets.append(at + len(body))
        body += name + struct.pack('<I', len(data)) + data
    return b'DXBC' + bytes(16) + struct.pack('<3I', 1, at + len(body), len(parts)) + struct.pack('<%dI' % len(parts), *offsets) + body


def signed(v):
    return v - (1 << 32) if v >> 31 else v


def added(a, b):
    number = lambda bits: struct.unpack('<f', struct.pack('<I', bits))[0]
    return struct.unpack('<I', struct.pack('<f', number(a) + number(b)))[0]


ANSWERS = {
    'mov': lambda a: a, 'not': lambda a: ~a & ALL, 'utof': lambda a: struct.unpack('<I', struct.pack('<f', a))[0], 'movc': lambda a, b, c: b if a else c,
    'iadd': lambda a, b: a + b & ALL, 'add': added, 'and': lambda a, b: a & b, 'or': lambda a, b: a | b, 'xor': lambda a, b: a ^ b,
    'ilt': lambda a, b: ALL * (signed(a) < signed(b)), 'ige': lambda a, b: ALL * (signed(a) >= signed(b)), 'ieq': lambda a, b: ALL * (a == b),
    'ine': lambda a, b: ALL * (a != b), 'ult': lambda a, b: ALL * (a < b),
}


def run(code, thread, fuel=4000):  # 解释着跑：答写进缓冲的那一串；转太久的答 None，不要这一段
    to, open_ = {}, []
    for i, (name, _, args) in enumerate(code):  # 先配好每一条跳去哪
        if name in ('if', 'loop', 'switch'): open_.append(dict(name=name, at=i, leave=[], cases={}, other=None, otherwise=None))
        elif name == 'else': open_[-1]['otherwise'] = i
        elif name == 'case': open_[-1]['cases'][args] = i
        elif name == 'default': open_[-1]['other'] = i
        elif name in ('break', 'breakc'): next(o for o in reversed(open_) if o['name'] != 'if')['leave'].append(i)
        elif name in ('continue', 'continuec'): to[i] = next(o for o in reversed(open_) if o['name'] == 'loop')['at'] + 1
        elif name in ('endif', 'endloop', 'endswitch'):
            o = open_.pop()
            if name == 'endif':
                to[o['at']] = (i if o['otherwise'] is None else o['otherwise']) + 1
                if o['otherwise'] is not None: to[o['otherwise']] = i + 1
            if name == 'endloop': to[i] = o['at'] + 1
            if name == 'endswitch': to[o['at']] = o['cases'], i if o['other'] is None else o['other']
            for q in o['leave']: to[q] = i + 1
    registers, array, said, at = [[0] * 4 for _ in range(14)], [[0] * 4 for _ in range(8)], [], 0
    def value(o):
        if o[0] == 'r': return [registers[o[1]][p] for p in o[2]]
        if o[0] == 'array': return [array[registers[o[2][0]][o[2][1]]][p] for p in o[1]]
        if o[0] == 'four': return o[1]
        return [registers[o[1]][o[2]] if o[0] == 'one' else o[1] & ALL if o[0] == 'number' else thread] * 4
    true = lambda args: (value(args[0])[0] != 0) == args[1]
    while at < len(code):
        fuel -= 1
        if not fuel: return None
        name, _, args = code[at]
        go = at + 1
        if name in ANSWERS:
            where, of = args
            of = [value(o) for o in of]
            row = registers[where[1]] if where[0] == 'r' else array[registers[where[2][0]][where[2][1]]]
            mask = where[2] if where[0] == 'r' else where[1]
            answers = [ANSWERS[name](*(o[p] for o in of)) if mask >> p & 1 else row[p] for p in range(4)]
            row[:] = answers
        elif name == 'fill': array[args[0]] = list(args[1])
        elif name == 'store': said.append(value(args)[0])
        elif name == 'if': go = go if true(args) else to[at]
        elif name in ('else', 'endloop', 'break', 'continue'): go = to[at]
        elif name in ('breakc', 'continuec'): go = to[at] if true(args) else go
        elif name == 'switch': go = to[at][0].get(value(args)[0], to[at][1])
        elif name == 'ret' or (name == 'retc' and true(args)): break
        at = go
    return said


def show(code):
    lines, inside = [], 0
    for name, _, args in code:
        inside -= name in ('else', 'endif', 'endloop', 'endswitch')
        lines.append('  ' * inside + name + (' %s' % (args,) if args is not None else ''))
        inside += name in ('if', 'else', 'loop', 'switch')
    return '\n'.join(lines) + '\n'


def main():
    translate, work, seed, count = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
    config = json.loads(sys.argv[5]) if len(sys.argv) > 5 else {}
    threads, made = (0, 1, 2, 3, 5), {}
    os.makedirs(work, exist_ok=True)
    for k in range(count):
        code = Maker(random.Random(seed * 100003 + k), config).make()
        want = [run(code, t) for t in threads]
        if None in want: continue
        made[k] = code, want
        with open('%s/%d' % (work, k), 'wb') as f: f.write(container(code, config.get('arrays')))
    subprocess.run([translate, work] + ['%s/%d' % (work, k) for k in made], check=True, stdout=subprocess.DEVNULL)
    missing, source, ready = collections.Counter(), ['#include "flow.h"'], []
    for k in made:
        with open('%s/%d.out' % (work, k)) as f: head, lacks, text = f.read().split('\n', 2)
        if not head.startswith('ok=1') or lacks != 'missing=':
            missing[head if lacks == 'missing=' else lacks] += 1
            continue
        text = re.sub(r'\[\[[^\]]*\]\]', '', text.replace('#include <metal_stdlib>', '').replace('using namespace metal;', ''))
        takes = re.search(r'kernel void keainie_main\((.*?)\)\s*\{', text, re.S)[1].split(',')
        gives = ['buffer' if 'u0' in p else 'uint3{ thread_, 0, 0 }' if 'tid' in p else '0' for p in takes]
        source.append('namespace n%d {\n%s\nvoid go(uint *buffer, uint thread_) { keainie_main(%s); }\n}' % (k, text, ', '.join(gives)))
        ready.append(k)
    source.append('int main()\n{\n' + ''.join('    each(%d, n%d::go);\n' % (k, k) for k in ready) + '}\n')
    with open(work + '/all.cpp', 'w') as f: f.write('\n'.join(source))
    subprocess.run(['clang++', '-std=c++20', '-O0', '-ftrivial-auto-var-init=pattern', '-w', '-I', HERE, '-o', work + '/all', work + '/all.cpp'], check=True)
    ours = collections.defaultdict(list)
    said = subprocess.run([work + '/all'], capture_output=True, text=True)
    for line in said.stdout.splitlines():
        k, _, *numbers = line.split()
        ours[int(k)].append([int(x, 16) for x in numbers])
    wrong = [k for k in ready if ours[k] != made[k][1]]
    for k in wrong[:5]:
        with open('%s/%d.txt' % (work, k), 'w') as f: f.write(show(made[k][0]))
        print('不一样：%s/%d.txt（译文是旁边的 .out）' % (work, k))
    print('种子 %d：跑了 %d 段，不一样 %d，翻不了 %d%s' % (seed, len(ready), len(wrong), sum(missing.values()), ''.join('；%s %d' % m for m in missing.most_common(3))))
    sys.exit(bool(wrong or missing or said.returncode or not ready))


main()
