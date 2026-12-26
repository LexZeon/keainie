#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""随便拼程序、随便挑停法，查几句不管什么样子都要成立的话（ADR 0320 第 4 条）。

leave-states.sh 是一格格想出来的样子，想不到的考不到；这里拿 leave-state.c 的词随机拼。同一个种子拼出来的一样。

用法：leave-random.py <keainie-base> <运行时的 ntdll.dll> <工作文件夹> <种子> <几个> [第几个…]
      leave-random.py <keainie-base> <ntdll.dll> <工作文件夹> --one <停法> <点掉哪扇窗口，- 是不点> <停以前等几秒> <两回中间几秒> <词…>
错的打出来：第几个、词、怎么停、哪句话不成立、流水账。末行是数。不开窗口；一起跑二十四个，多半在睡，五百个约二十分钟。
"""
import os, random, shutil, subprocess, sys, threading, time

AT_ONCE = 24
# 底座的两个数：几秒没响应算不理人；强行停、注销最多等多久
HUNG, ENOUGH = 5, 30
STARTS = .1  # 叫停的要这么久才开得起来，这以前关了的窗口它看不到
# 停法和各占几份。app 是 App 真走的：先不带秒数，答了不走，过一会儿再带秒数
WAYS = {'app': 8, 'soft': 4, 'hard': 5, 'twice': 4, 'both': 2, 'logout': 5, 'soft-logout': 3, 'quit': 2, 'quit-soft': 1}

# 做完就往下走的词；别的一直做下去，要等别人（窗口关了、别的线程完了）才往下
SHORT = 'com message show hidden hide reveal drop bye swap tuck no heavy ask late hand pool long nap doze glance events eping box save psave rsave fsave'.split()
SAVES = ('save', 'psave', 'rsave', 'fsave')
# 睡着只等消息的，和取着消息、可看不出闲不闲的
IDLE, TAKES = ('pump', 'stay', 'cwait'), ('pump', 'epump', 'stay', 'cwait', 'poll', 'mwait', 'mjoin', 'ejoin', 'dlg')
PUMPS, JOINS = ('pump', 'epump'), ('join', 'mjoin', 'ejoin')
LOOPS = ('mwait', 'epump')


def pick(rng, **weights):
    return rng.choices(list(weights), list(weights.values()))[0]


def tail(rng):
    """窗口关了、离开消息循环以后做什么"""
    words = []
    if rng.random() < .3:
        words.append(pick(rng, nap=1, doze=1))
    if rng.random() < .35:
        words += ['heavy'] * (rng.random() < .3) + ['show'] + ['events'] * (rng.random() < .5)
    if rng.random() < .2:
        words.append(f'box:{rng.choice([2, 8, 25])}')
    if rng.random() < .85:
        words.append(f"{pick(rng, save=5, psave=4, rsave=2, fsave=1)}:{rng.choice([2, 4, 8, 8, 14, 20])}")
    if rng.random() < .4:
        words.append(pick(rng, stay=2, cwait=1, poll=1, mwait=1, sleep=1))
    return words


def thread(rng, lead, more):
    """一条线程的词。lead：主线程；more：还有别的线程"""
    loop = lambda: pick(rng, stay=4, pump=3, cwait=2, poll=2, mwait=2, sleep=1, dlg=1)
    lends = lambda: [f"{rng.choice(['hand', 'pool'])}:{rng.choice([4, 10])}"] * (rng.random() < .15)
    flags = lambda: lends() + rng.choices([[], ['bye'], ['swap'], ['tuck'], [f'late:{rng.choice([2, 8, 14, 20])}'], ['no'], [f'ask:{rng.choice([2, 9])}']], [5, 3, 2, 2, 3, 1, 2])[0]
    kind = pick(rng, app=9, splash=4, tray=2, worker=3 if not lead else 0, joiner=2 if lead and more else 0, any=5)
    if kind == 'app':
        words = ['hidden'] * (rng.random() < .2) + flags() + ['show', pick(rng, pump=3, epump=1)] + tail(rng)
    elif kind == 'splash':
        words = ['show', 'drop'] + rng.choice([['doze'], ['doze', 'doze'], ['nap'], ['nap', 'nap', 'nap']]) + flags() + ['show', loop()] + tail(rng)
    elif kind == 'tray':
        words = flags() + ['show', 'hide', rng.choice(['doze', 'nap', loop(), f'psave:{rng.choice([4, 8])}']), loop()]
    elif kind == 'worker':
        words = rng.choice([['wait'], ['com'], ['doze'], ['nap', 'hidden'], ['message']]) + [rng.choice(['save:8', 'save:14', 'sleep', 'stay', 'nurse'])]
    elif kind == 'joiner':
        words = rng.choice([[], ['show', 'drop'], ['hidden'], ['show', 'pump'], ['show', 'epump'], ['show', 'eping', 'pump']]) + [rng.choice(JOINS)] + tail(rng)
    else:
        some = SHORT + ['pump', 'epump', 'stay', 'poll', 'mwait', 'cwait', 'sleep', 'dlg'] + ['wait', *JOINS] * (more and lead) + ['wait'] * (not lead)
        words = [w + f':{rng.choice([2, 5, 8, 14])}' if w in (*SAVES, 'box', 'late', 'ask', 'hand', 'pool') else w for w in rng.choices([w for w in some if w != 'long'], k=rng.randint(2, 8))]
    # 主线程走完，整个程序就没了，别的线程存到一半的也断：多半像真程序那样等它们
    if lead and more and rng.random() < .8 and words[-1] not in ('stay', 'poll', 'mwait', 'cwait', 'sleep', 'dlg'):
        words.append(pick(rng, join=3, ejoin=1))
    return words[:9]


class Case:
    def __init__(self, rng):
        count = rng.choices([1, 2, 3], [5, 4, 2])[0]
        self.threads = [thread(rng, i == 0, count > 1) for i in range(count)]
        self.way = pick(rng, **WAYS)
        self.click = rng.choices(['', 'main', 'other'], [6, 3, 1])[0]
        self.before, self.between = round(rng.choice([0, rng.random() * 2, rng.random() * 8]), 2), round(rng.choice([0, 1, rng.random() * 8]), 2)

    def words(self):
        return ' / '.join(' '.join(words) for words in self.threads)

    def __str__(self):
        click = f'，先点掉 {self.click}' if self.click else ''
        return f'{self.words()}｜{self.way}{click}，过 {self.before} 秒停，中间 {self.between} 秒'


class Told:
    """流水账：到某一刻为止，每条线程在做哪个词，哪几扇窗口开着，存到哪"""

    def __init__(self, case, lines):
        self.case, self.lines = case, lines

    @classmethod
    def read(cls, case, path):
        lines = []
        for line in open(path, errors='replace'):
            part = line.split(None, 3)
            if len(part) >= 3 and line.endswith('\n'):
                lines.append((int(part[0]) / 1000, int(part[1]), part[2], part[3].strip() if len(part) > 3 else ''))
        return cls(case, lines)

    def until(self, at):
        return Told(self.case, [line for line in self.lines if line[0] <= at])

    def of(self, thread, *kinds):
        return [line for line in self.lines if line[1] == thread and line[2] in kinds]

    def seen(self, thread):
        """这条线程看得见的顶层窗口，弹着的框也算：句柄到什么时候开出来的"""
        out = {}
        for at, _, kind, what in self.of(thread, 'open', 'reveal', 'hide', 'gone', 'box', 'answered'):
            if kind in ('open', 'reveal', 'box'):
                out[what] = at
            else:
                out.pop(what, None)
        return out

    def had_window(self, thread):
        """开过看得见的窗口，或者现在有藏着的"""
        hidden = {line[3] for line in self.of(thread, 'hidden')} - {line[3] for line in self.of(thread, 'gone')}
        return bool(hidden or self.of(thread, 'open', 'reveal', 'box'))

    def idles(self, thread):
        """睡着只等消息；主循环带着自己的事件等，从收窗口以前就是那样的也算"""
        if self.doing(thread) in LOOPS:
            shut = [line[0] for line in self.lines if line[2] in ('hide', 'gone')]
            return not shut or self.word(thread)[1] < max(shut) - STARTS
        return self.doing(thread) in IDLE

    def left_alone(self, thread, began):
        """有一扇窗口，说结束（没说成的照 began）时开着，以后这条线程一扇窗口也没收过"""
        shut = max([line[0] for line in self.of(thread, 'hide', 'gone')], default=0)
        said = {line[3]: line[0] for line in self.of(thread, 'told')}
        return any(at <= said.get(hwnd, began) and shut < said.get(hwnd, began) for hwnd, at in self.seen(thread).items())

    def heard(self, thread, hwnd):
        """跟它说过要结束：说的是这一扇，或者是那时候看得见的别的窗口（以后开的都是收尾用的，不另说）"""
        return any(line[1:3] == (thread, 'told') and (line[3] == hwnd or line[3] in Told(self.case, self.lines[:n]).seen(thread))
                   for n, line in enumerate(self.lines))

    def word(self, thread):
        """在做第几个词、什么时候开始的；还没开始的 None"""
        words = self.of(thread, 'word')
        return (int(words[-1][3].split()[0]), words[-1][0]) if words else None

    def doing(self, thread):
        word = self.word(thread)
        words = self.case.threads[thread]
        if not word or word[0] >= len(words) or self.of(thread, 'over', 'quits'):
            return ''
        return words[word[0]].split(':')[0]

    def saving(self, thread):
        """存到一半的：没存完的第几份、是不是在 WM_ENDSESSION 里存"""
        begun = [what for _, _, _, what in self.of(thread, 'save', 'lend')]
        done = {what for _, _, _, what in self.of(thread, 'done', 'lent')}
        return [what for what in begun if what not in done]

    def in_end(self, thread):
        """还在 WM_ENDSESSION 里没出来"""
        said = self.of(thread, 'told', 'kept', 'out')
        return bool(said) and said[-1][2] == 'told'

    def box(self, thread):
        """弹着框，用户还没答：什么时候弹的"""
        boxes = self.of(thread, 'box', 'answered')
        return boxes[-1][0] if boxes and boxes[-1][2] == 'box' else None

    def will_save(self, thread, busy=()):
        """手上的事做下去，不用谁再动它，就会存盘"""
        word = self.word(thread)
        words = self.case.threads[thread]
        if not word or self.of(thread, 'over', 'quits') or thread in busy:
            return False
        for i in range(word[0], len(words)):
            name = words[i].split(':')[0]
            if name in SAVES and not (i == word[0] and self.of(thread, 'done') and self.of(thread, 'done')[-1][0] >= word[1]):
                return True
            if name in PUMPS and any(line[0] >= word[1] for line in self.of(thread, 'gone')) and i == word[0]:
                continue
            if name in JOINS and not any(self.runs_on(t) for t in range(1, len(self.case.threads)) if t != thread):
                continue
            if name not in SHORT:
                return False
        return False

    def runs_on(self, thread):
        """这条线程没人动它就一直在"""
        word = self.word(thread)
        words = self.case.threads[thread]
        if self.of(thread, 'over', 'quits'):
            return False
        return not word or any(w.split(':')[0] not in SHORT for w in words[word[0] + self.left_loop(thread):])

    def left_loop(self, thread):
        word = self.word(thread)
        return int(self.doing(thread) in PUMPS and any(line[0] >= word[1] for line in self.of(thread, 'gone')))


# 包不住的，一条一行：什么样子（从 began 开始停、没了的时候，这条线程还有没存完的）、为什么。ADR 0320 第 4 条的脚注写着
EXEMPT = [
    ('说结束的时候它的窗口开着，说完一扇也没收过，存盘不在 WM_ENDSESSION 里：真 Windows 也断（脚注三、七）。弹着的框也是窗口，它自己答应（脚注八）',
     lambda told, thread, began: told.left_alone(thread, began + STARTS) and not told.in_end(thread)),
    ('没开过窗口的线程的事：说完了还有窗口开着的，同上；从来没有窗口的，真 Windows 也断（脚注一）；还没开始写的，和闲着的线程一样（脚注七）',
     lambda told, thread, began: not told.had_window(thread) and (any_seen(told) or not told.saving(thread) or not any(
         told.had_window(t) for t in range(len(told.case.threads))))),
    ('窗口在停以前就关了、藏了，程序还有别的窗口开着：和主线程在等窗口线程的一样（脚注七）',
     lambda told, thread, began: not told.until(began + STARTS).seen(thread) and any_seen(told, thread)),
]
# 走以前没跟它说过结束的，只有一种：用户自己按的 Cmd-Q 只问一遍，后来开的窗口问不到（脚注九）
ASKED_ONCE = lambda quit_at, opened: quit_at and opened > quit_at  # noqa: E731


def any_seen(told, but=None):
    return any(told.seen(t) for t in range(len(told.case.threads)) if t != but)


class Run:
    def __init__(self, base, ntdll, warm, home, case):
        self.base, self.case, self.home, self.wrong = base, case, home, []
        subprocess.run(['cp', '-cR', warm, home], check=True)
        self.stage = home + '/stage'
        os.mkdir(self.stage)
        self.file = home + '/drive_c/saved.txt'
        open(self.file + '.log', 'w').close()
        self.env = dict(os.environ, KEAINIE_BASE_HOME=home, KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_STAGE=self.stage)
        self.program = subprocess.Popen([base, '--ntdll-start', ntdll, 'state.exe', 'C:\\saved.txt', *case.words().split()],
                                        cwd=home + '/drive_c', env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.died, self.quit_at, self.hard_at = None, None, None
        threading.Thread(target=self.watch, daemon=True).start()

    def watch(self):
        self.program.wait()
        self.died = time.time()

    def gone(self, wait=0.0):
        until = time.time() + wait
        while not self.died and time.time() < until:
            time.sleep(.02)
        return bool(self.died)

    def told(self):
        return Told.read(self.case, self.file + '.log')

    def bad(self, what):
        self.wrong.append(what)

    def say(self, line):
        with open(self.stage + '/in', 'a') as f:
            f.write(line + '\n')

    def click(self, title):
        self.say('windows')
        for _ in range(50):
            time.sleep(.1)
            try:
                found = [line.split() for line in open(self.stage + '/out') if line.split()[-1:] == [title]]
            except OSError:
                continue
            if found:
                return self.say(f'close {found[0][1]}')

    def stop(self, *seconds):
        """停一回：答的退出码、从什么时候起。查这一回有没有弄断东西"""
        began = time.time()
        self.hard_at = began if seconds else self.hard_at
        try:
            done = subprocess.run([self.base, '--stop', *seconds], env=self.env, capture_output=True, timeout=75)
        except subprocess.TimeoutExpired:
            asking = any(self.told().box(t) for t in range(len(self.case.threads)))
            if not asking:
                self.bad(f'停了 75 秒还不回来')
            return None, began
        code, said = done.returncode, done.stdout.decode(errors='replace')
        took = time.time() - began
        if code == 0:
            self.gone(2) or self.bad('答都停了，程序还在')
            left = subprocess.run([self.base, '--list'], env=self.env, capture_output=True).stdout.decode(errors='replace')
            not left or self.bad(f'答都停了，还有：{left}')
            self.check(began, self.hard_at and self.died and self.died - self.hard_at >= ENOUGH - 1)
        elif code == 2 and not seconds:
            now = self.told()
            if self.gone() and not now.of(0, 'quits'):
                self.bad(f'答「{said.split()[0] if said else ""}」，可是程序没了')
                self.check(began, False)
        else:
            self.bad(f'停的退出码是 {code}：{said}')
        idle = not seconds and self.idle(began)
        if code == 0 and idle and took > idle:
            self.bad(f'没有事做的，停了 {took:.1f} 秒')
        if code == 2 and idle:
            self.bad(f'没有事做的，答「{said.split()[0] if said else ""}」')
        return code, began

    def idle(self, at):
        """at 那时候每条线程都闲着，窗口都好好地答应：最多几秒该走。带着自己的事件等的多给 1 秒，看它是不是真没事"""
        told, most = self.told().until(at), 1
        plain = ('com', 'message', 'show', 'hidden', 'hide', 'reveal', 'drop', 'nap', 'doze', 'events', 'glance', *LOOPS, *IDLE)
        for t, words in enumerate(self.case.threads):
            word = told.word(t)
            if not word or any(w not in plain for w in words) or at - word[1] < 1 or told.left_loop(t) or not told.idles(t):
                return None
            most = 2.5 if told.doing(t) in LOOPS else most
        return most

    def quit_is_over(self):
        """按过 Cmd-Q、给它收尾的 30 秒到了"""
        return bool(self.quit_at and self.died and self.died - self.quit_at >= ENOUGH - 1)

    def check(self, began, late):
        """程序没了：它没做完的事是不是给弄断了。late：带着秒数、等到了点"""
        told = self.told()
        if told.of(0, 'quits'):
            return
        told = told.until(self.died)
        for t in range(len(self.case.threads)):
            left = told.saving(t)
            what = f'第 {t} 条线程的第 {left[-1]} 份存到一半' if left else '弹着框，用户还没答' if told.box(t) else f'第 {t} 条线程收着尾，就要存盘' if told.will_save(t) else ''
            if what and not late and not any(rule(told, t, began) for _, rule in EXEMPT):
                self.bad(f'{what}，停了 {self.died - began:.1f} 秒，没了')
            # 开着的、在取消息的窗口，走以前要跟它说过
            for hwnd, opened in told.seen(t).items():
                since = max(opened, told.word(t)[1])
                if told.doing(t) in TAKES and self.died - max(since, began) > HUNG + 3 and not told.heard(t, hwnd) and not ASKED_ONCE(self.quit_at, opened):
                    self.bad(f'第 {t} 条线程的窗口取着消息，开了 {self.died - since:.1f} 秒，一直没跟它说要结束')

    def stays(self, after):
        """没停成的：10 秒以后还好好的，存着的都存完"""
        until = after + 10
        while time.time() < until:
            if self.gone():
                break
            time.sleep(.1)
        told = self.told()
        if self.gone():
            # 用户自己按过 Cmd-Q 的，答应了、存完了就走
            if not told.of(0, 'quits') and not self.quit_at:
                self.bad(f'说了不走，过 {self.died - after:.1f} 秒没了')
                self.check(after, self.quit_is_over())
            return
        open(self.file + '.ping', 'w').close()
        asked = time.time()
        waits = {t for t in range(len(self.case.threads)) if told.doing(t) in TAKES and (told.seen(t) or told.of(t, 'hidden')) and not told.left_loop(t) and not told.in_end(t)}
        while waits and time.time() < asked + 4:
            time.sleep(.1)
            now = self.told()
            waits = {t for t in waits if now.doing(t) == told.doing(t) and not now.in_end(t) and not any(line[0] >= asked - 1 for line in now.of(t, 'pong')) and (now.seen(t) or now.of(t, 'hidden'))}
        if waits and not self.gone():
            self.bad(f'没停成以后，第 {sorted(waits)[0]} 条线程的窗口收不到消息了')
        until = time.time() + 50
        while time.time() < until and not self.gone():
            now = self.told()
            if not any(now.saving(t) or now.will_save(t) for t in range(len(self.case.threads))):
                return
            time.sleep(.3)
        now = self.told()
        if self.gone() and not now.of(0, 'quits'):
            self.bad('说了不走，存着盘的时候没了')

    def go(self):
        case = self.case
        for line in self.program.stdout:
            if b'ready' in line:
                break
        if case.click:
            self.click(case.click)
        self.gone(case.before)
        way, code, began = case.way, None, time.time()
        if way in ('quit', 'quit-soft'):
            self.say('quit')
            self.quit_at = began
            # 没响应的线程先等 5 秒，一条条来
            self.gone(ENOUGH + HUNG * len(case.threads) + 5 if way == 'quit' else case.between)
            if self.gone():
                return self.check(began, self.quit_is_over())
        if way == 'both':
            early = threading.Thread(target=self.stop)
            early.start()
            time.sleep(1)
            self.stop(str(ENOUGH))
            return early.join()
        if way == 'hard':
            return self.stop(str(ENOUGH))
        if way not in ('logout', 'quit'):
            code, began = self.stop()
            if code != 2 or way in ('soft', 'quit-soft'):
                return code == 2 and self.stays(time.time())
            if way == 'twice':
                self.gone(case.between)
                code, began = self.stop()
                return code == 2 and self.stays(time.time())
            self.gone(case.between)
            if way == 'app':
                return self.stop(str(ENOUGH))
        if way in ('logout', 'soft-logout') and not self.gone():
            began = time.time()
            self.say('logout')
            # 一条条问（弹框的等用户答），答应了再给 30 秒
            if self.gone(ENOUGH * 2 + 15):
                return self.check(began, self.died - began >= ENOUGH - 1)
        return self.stays(time.time())

    def end(self):
        """收掉它，答流水账"""
        subprocess.run([self.base, '--stop', '0'], env=self.env, capture_output=True, timeout=60)
        self.gone(5) or self.program.kill()
        told = self.told()
        shutil.rmtree(self.home)
        return told


def one(base, ntdll, warm, home, case):
    run = Run(base, ntdll, warm, home, case)
    try:
        run.go()
    except Exception as error:  # 考题自己的毛病也要看得见
        run.bad(f'考题出错：{error!r}')
    told = run.end()
    return run.wrong, told


def main():
    base, ntdll, top = (os.path.realpath(p) for p in sys.argv[1:4])
    here = os.path.dirname(os.path.realpath(__file__))
    top += '/random'
    shutil.rmtree(top, ignore_errors=True)
    warm = top + '/warm'
    os.makedirs(warm + '/drive_c')
    os.mkdir(warm + '/dosdevices')
    os.symlink('../drive_c', warm + '/dosdevices/c:')
    subprocess.run(['x86_64-w64-mingw32-gcc', '-O1', '-Wall', '-Wextra', '-Werror', '-static', '-o', warm + '/drive_c/state.exe', here + '/leave-state.c', '-lole32'], check=True)
    # 头一回开要从头登记：开好一个，别的都从它拷
    subprocess.run([base, '--ntdll-start', ntdll, 'state.exe', 'C:\\saved.txt', 'doze'], cwd=warm + '/drive_c', stdin=subprocess.DEVNULL, capture_output=True,
                   env=dict(os.environ, KEAINIE_BASE_HOME=warm, KEAINIE_BASE_HEADLESS='1'))
    if sys.argv[4] == '--one':
        case = Case(random.Random(0))
        case.way, click, before, between = sys.argv[5:9]
        case.click, case.before, case.between = click.strip('-'), float(before), float(between)
        case.threads = [words.split() for words in ' '.join(sys.argv[9:]).split('/')]
        cases = [(0, case)]
    else:
        seed, count = int(sys.argv[4]), int(sys.argv[5])
        wanted = [int(n) for n in sys.argv[6:]] or range(1, count + 1)
        cases = [(n, Case(random.Random(f'{seed} {n}'))) for n in wanted]
    lock, left, bad = threading.Lock(), iter(cases), []

    def work():
        while True:
            with lock:
                n, case = next(left, (None, None))
            if case is None:
                return
            wrong, told = one(base, ntdll, warm, f'{top}/{n}', case)
            with lock:
                if wrong:
                    bad.append(n)
                    print(f'不对 {n}：{case}', *(f'    {what}' for what in wrong), sep='\n')
                if wrong or sys.argv[4] == '--one':
                    start = told.lines[0][0] if told.lines else 0
                    print(*(f'      {at - start:6.2f} {t} {kind} {what}' for at, t, kind, what in told.lines), sep='\n', flush=True)

    workers = [threading.Thread(target=work) for _ in range(AT_ONCE)]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    shutil.rmtree(top)
    print(f'{len(cases)} 个，不对 {len(bad)} 个' + (f'：{" ".join(map(str, sorted(bad)))}' if bad else ''))
    sys.exit(bool(bad))


main()
