#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""随便拼程序、随便挑停法，查几句不管什么样子都要成立的话（ADR 0320 第 4 条）。

leave-states.sh 是一格格想出来的样子，想不到的考不到；这里拿 leave-state.c 的词随机拼。同一个种子拼出来的一样。

用法：leave-random.py <keainie-base> <运行时的 ntdll.dll> <工作文件夹> <种子> <几个> [第几个…]
      leave-random.py <keainie-base> <ntdll.dll> <工作文件夹> --one <停法> <点掉哪扇窗口> <停以前等几秒> <两回中间几秒> <停了几秒按键> <词…>（- 是不点、不按；头一个词是 background 的放在后台优先级跑）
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
SHORT = 'com message show hidden hide reveal drop bye swap tuck fold later stuck no mind heavy ask late endfeed hand pool grind relay kid shell batch long nap doze glance events eping box save psave rsave fsave cook feed'.split()
SAVES = ('save', 'psave', 'rsave', 'fsave', 'cook', 'feed')
# 睡着只等消息的，和取着消息、可看不出闲不闲的
IDLE, TAKES = ('pump', 'stay', 'cwait'), ('pump', 'epump', 'stay', 'cwait', 'poll', 'mwait', 'mjoin', 'ejoin', 'kmwait', 'dlg')
PUMPS, JOINS, KIDS = ('pump', 'epump'), ('join', 'mjoin', 'ejoin'), ('kwait', 'kmwait')
LENDS = ('hand', 'pool', 'grind', 'relay')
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
        words.append(f"{pick(rng, save=5, psave=4, rsave=2, fsave=1, cook=1, feed=1)}:{rng.choice([2, 4, 8, 8, 14, 20])}")
    if rng.random() < .4:
        words.append(pick(rng, stay=2, cwait=1, poll=1, mwait=1, sleep=1))
    return words


def thread(rng, lead, more):
    """一条线程的词。lead：主线程；more：还有别的线程"""
    loop = lambda: pick(rng, stay=4, pump=3, cwait=2, poll=2, mwait=2, sleep=1, dlg=1)
    lends = lambda: [f"{rng.choice(LENDS)}:{rng.choice([4, 10])}"] * (rng.random() < .15)
    flags = lambda: lends() + rng.choices([[], ['bye'], ['swap'], ['tuck'], [f'late:{rng.choice([2, 8, 14, 20])}'], [f'endfeed:{rng.choice([4, 8, 14])}'], ['no'], ['mind'], ['later'], ['stuck'], [f'ask:{rng.choice([2, 9])}']], [5, 3, 2, 2, 3, 1, 1, 1, 1, .3, 2])[0]
    kind = pick(rng, app=9, splash=4, tray=2, hidden=2, worker=3 if not lead else 0, dialog=1 if not lead else 0, joiner=2 if lead and more else 0, any=5)
    if kind == 'app':
        words = ['hidden'] * (rng.random() < .2) + flags() + ['show', pick(rng, pump=3, epump=1)] + tail(rng)
    elif kind == 'splash':
        words = ['show', 'drop'] + rng.choice([['doze'], ['doze', 'doze'], ['nap'], ['nap', 'nap', 'nap']]) + flags() + ['show', loop()] + tail(rng)
    elif kind == 'tray':
        words = flags() + ['show', 'hide', rng.choice(['doze', 'nap', loop(), f'psave:{rng.choice([4, 8])}']), loop()]
    elif kind == 'hidden':
        words = lends() + rng.choices([[], ['fold'], ['later'], ['endfeed:8']], [1, 3, 2, 1])[0] + ['hidden', pick(rng, pump=4, epump=1, poll=1)] + tail(rng)
    elif kind == 'dialog':
        words = ['dlg'] + tail(rng) * (rng.random() < .3)
    elif kind == 'worker':
        words = rng.choice([['wait'], ['com'], ['doze'], ['nap', 'hidden'], ['message']]) + [rng.choice(['save:8', 'save:14', 'cook:8', 'feed:8', 'sleep', 'stay', 'nurse'])]
    elif kind == 'joiner':
        words = rng.choice([[], ['show', 'drop'], ['hidden'], ['show', 'pump'], ['show', 'epump'], ['show', 'eping', 'pump']]) + [rng.choice(JOINS)] + tail(rng)
    else:
        some = SHORT + ['pump', 'epump', 'stay', 'poll', 'mwait', 'cwait', 'sleep', 'dlg'] + ['wait', *JOINS] * (more and lead) + ['wait'] * (not lead)
        words = [w + f':{rng.choice([2, 5, 8, 14])}' if w in (*SAVES, *LENDS, 'box', 'late', 'endfeed', 'ask') else w for w in rng.choices([w for w in some if w not in ('long', 'kid', 'shell', 'batch', 'stuck')], k=rng.randint(2, 8))]
    # 主线程走完，整个程序就没了，别的线程存到一半的也断：多半像真程序那样等它们
    if lead and more and rng.random() < .8 and words[-1] not in ('stay', 'poll', 'mwait', 'cwait', 'sleep', 'dlg'):
        words.append(pick(rng, join=3, ejoin=1))
    return words[:9]


def launcher(rng):
    """开一个子进程，等它走了再收拾"""
    return rng.choices([['show', 'drop'], ['show', 'hide'], ['hidden'], []], [5, 2, 2, 1])[0] + [pick(rng, kid=2, shell=1, batch=2), pick(rng, kwait=4, kmwait=3, stay=2)] + tail(rng)


class Case:
    def __init__(self, rng):
        count = rng.choices([1, 2, 3], [5, 4, 2])[0]
        self.threads, self.kid = [thread(rng, i == 0, count > 1) for i in range(count)], []
        if rng.random() < .2:
            self.threads[0] = launcher(rng)
            self.kid = [rng.choice([['sleep'], ['save:8'], ['nap', 'save:4'], ['cook:8'], ['cook:20'], ['feed:8']]) if rng.random() < .45 else thread(rng, True, False)]
        self.low = rng.random() < .1  # 放在后台优先级跑
        self.press = round(rng.random() * 8, 2) if rng.random() < .2 else None
        self.way = pick(rng, **WAYS)
        self.click = rng.choices(['', 'main', 'other'], [6, 3, 1])[0]
        self.before, self.between = round(rng.choice([0, rng.random() * 2, rng.random() * 8]), 2), round(rng.choice([0, 1, rng.random() * 8]), 2)

    def words(self):
        return ' + '.join(' / '.join(' '.join(words) for words in program) for program in (self.threads, self.kid) if program)

    def __str__(self):
        click = f'，先点掉 {self.click}' if self.click else ''
        press = '' if self.press is None else f'，停了 {self.press} 秒按键'
        return f'{"（后台优先级）" * self.low}{self.words()}｜{self.way}{click}，过 {self.before} 秒停，中间 {self.between} 秒{press}'


class Told:
    """一个程序的流水账：到某一刻为止，每条线程在做哪个词，哪几扇窗口开着，存到哪。words 是每条线程的词，opener 是开它的那个的"""

    def __init__(self, words, lines, opener=None, died=None, kid_died=None):
        self.words, self.lines, self.opener, self.died, self.kid_died = words, lines, opener, died, kid_died
        self.threads = range(len(words))

    def gone_by(self, at):
        return bool(self.died and self.died <= at)

    def until(self, at):
        return Told(self.words, [line for line in self.lines if line[0] <= at], self.opener and self.opener.until(at), self.died, self.kid_died)

    def of(self, thread, *kinds):
        return [line for line in self.lines if line[1] == thread and line[2] in kinds]

    def seen(self, thread):
        """这条线程看得见的顶层窗口，弹着的框也算：句柄到什么时候开出来的。线程没了，窗口也没了"""
        out = {}
        if self.of(thread, 'over'):
            return out
        for at, _, kind, what in self.of(thread, 'open', 'reveal', 'hide', 'gone', 'box', 'answered'):
            if kind in ('open', 'reveal', 'box'):
                out[what] = at
            else:
                out.pop(what, None)
        return out

    def shuts(self, thread):
        """什么时候（流水账第几行）收起过看得见的窗口。藏着的没了不算"""
        return [(line[0], n) for n, line in enumerate(self.lines) if line[1] == thread and line[2] in ('hide', 'gone', 'answered')
                and line[3] in Told(self.words, self.lines[:n]).seen(thread)]

    def hidden(self, thread):
        """现在有藏着的窗口"""
        return bool({line[3] for line in self.of(thread, 'hidden')} - {line[3] for line in self.of(thread, 'gone')})

    def had_window(self, thread):
        """开过看得见的窗口，或者现在有藏着的，或者跟它说过"""
        return self.hidden(thread) or bool(self.of(thread, 'open', 'reveal', 'box', 'told'))

    def lent_hand(self):
        """有过窗口，没了的时候（还在的，现在）一扇看得见的也没有，也不是自己走的：它开的没有窗口的子进程要护着"""
        last = self.until(self.died) if self.died else self
        return any(self.had_window(t) for t in self.threads) and not any_seen(last) and not self.of(0, 'quits')

    def windowless(self):
        """整个程序从来没有过窗口"""
        return not any(self.of(t, 'open', 'hidden', 'box') for t in self.threads)

    def idles(self, thread, began):
        """睡着只等消息；主循环带着自己的事件等，从收窗口、停以前就是那样的也算"""
        if self.doing(thread) in LOOPS:
            shut = [line[0] for line in self.lines if line[2] in ('hide', 'gone', 'answered')]
            return not shut or self.word(thread)[1] < min(max(shut), began) - STARTS
        return self.doing(thread) in IDLE

    def left_alone(self, thread, began):
        """有一扇窗口，说结束（没说成的照 began）时开着，以后这条线程一扇窗口也没收过（fsave 一直在收）。看着别的窗口说过了、
        这一回说过了才开的是收尾用的，不算"""
        # 停以前就弹着的框，它自己答应了。等到子进程走了才弹的，跟它说的时候也已经弹着
        popped = self.box(thread)
        if popped and popped <= max(began, (self.kid_died or 0) + STARTS):
            return True
        words = self.words[thread]
        # fsave 从头到尾一直在收、在放：做到什么时候，就收到什么时候
        steps = [(int(line[3].split()[0]), line[0], n) for n, line in enumerate(self.lines) if line[1:3] == (thread, 'word')]
        flips = [after[1:] for (word, *_), after in zip(steps, steps[1:] + [(0, self.lines[-1][0] + 60, len(self.lines))]) if word < len(words) and words[word].startswith('fsave')]
        shut = max(self.shuts(thread) + flips, default=(0, 0))
        # 说的时候看得见的都算说过：弹着的框没记句柄。同一趟里刚跟别的窗口说过、它才开的是收尾用的，不算
        there = {n: Told(self.words, self.lines[:n]).seen(thread) for n, line in enumerate(self.lines) if line[1:3] == (thread, 'told')}
        there = {n: {hwnd: at for hwnd, at in seen.items() if not any(self.lines[was][0] <= at <= self.lines[n][0] < self.lines[was][0] + STARTS for was in there if was < n)}
                 for n, seen in there.items()}
        said = {hwnd: (self.lines[n][0], n) for n, seen in there.items() for hwnd in (self.lines[n][3], *seen)}
        # 说完了、说过的收起来了：在收尾。说的时候有看得见的窗口，藏着的没了不算
        shown = {hwnd for seen in there.values() for hwnd in seen}
        closing = any(line[1] == thread and line[2] in ('hide', 'gone') and n > said.get(line[3], (0, n))[1] and (line[3] in shown or not shown) for n, line in enumerate(self.lines))
        late = lambda opened: closing or any(began - STARTS <= at <= opened for at, _ in said.values())
        kept = lambda hwnd, opened: opened <= said.get(hwnd, (began, 0))[0] and shut < said.get(hwnd, (began, 0))
        return any(kept(hwnd, opened) and (hwnd in said or not self.heard(thread, hwnd) and not late(opened)) for hwnd, opened in self.seen(thread).items())

    def heard(self, thread, hwnd):
        """跟它说过要结束：说的是这一扇，或者那时候它有别的窗口、框看得见（以后开的都是收尾用的，不另说）"""
        return any(line[1:3] == (thread, 'told') and (line[3] == hwnd or Told(self.words, self.lines[:n]).seen(thread))
                   for n, line in enumerate(self.lines))

    def word(self, thread):
        """在做第几个词、什么时候开始的；还没开始的 None"""
        words = self.of(thread, 'word')
        return (int(words[-1][3].split()[0]), words[-1][0]) if words else None

    def doing(self, thread):
        word = self.word(thread)
        words = self.words[thread]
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
        words = self.words[thread]
        if not word or self.of(thread, 'over', 'quits') or thread in busy:
            return False
        for i in range(word[0], len(words)):
            name = words[i].split(':')[0]
            if name in SAVES and not (i == word[0] and self.of(thread, 'done') and self.of(thread, 'done')[-1][0] >= word[1]):
                return True
            if name in PUMPS and any(line[0] >= word[1] for line in self.of(thread, 'gone')) and i == word[0]:
                continue
            if name in JOINS and not any(self.runs_on(t) for t in self.threads[1:] if t != thread):
                continue
            if name in KIDS:
                continue
            if name not in SHORT:
                return False
        return False

    def runs_on(self, thread):
        """这条线程没人动它就一直在"""
        word = self.word(thread)
        words = self.words[thread]
        if self.of(thread, 'over', 'quits'):
            return False
        return not word or any(w.split(':')[0] not in SHORT for w in words[word[0] + self.left_loop(thread):])

    def left_loop(self, thread):
        word = self.word(thread)
        return int(self.doing(thread) in PUMPS and any(line[0] >= word[1] for line in self.of(thread, 'gone')))


    def awaits(self):
        """有线程停在子进程上"""
        return any(self.doing(t) in KIDS for t in self.threads)

    def quiet(self, began, idle_kid=False):
        """都看得出没有事做了：再过几秒该走。看不出来的、还有事的 None。停是从 began 开始的。idle_kid：子进程还在，也没有事做了，该先收它"""
        most = 1 if any(self.seen(t) for t in self.threads) and all(self.seen(t) for t in self.threads if self.had_window(t)) else 2.5
        if self.of(0, 'quits'):
            return None
        for t in self.threads:
            doing, watched = self.doing(t), self.had_window(t)
            if self.saving(t):
                return None
            if doing in KIDS and idle_kid and not self.seen(t) and not self.in_end(t):
                # 停的当口才没了窗口，程序还有别的窗口开着：看不出它等到了要做什么，不理人（脚注六）
                if any_seen(self) and any(line[0] >= began for line in self.of(t, 'hide', 'gone')):
                    return None
                continue
            if self.of(t, 'over'):
                # 收过窗口、说过的线程没了，换看主线程
                if watched and not self.idles(0, began):
                    return None
                continue
            if self.will_save(t) or self.box(t) or self.in_end(t) or doing in SHORT:
                return None
            if not watched:
                continue
            if self.seen(t):
                if not self.left_alone(t, began + STARTS):
                    return None
                # 停了以后弹出来的框是在问用户，等到点为止
                if doing == 'dlg' and max(self.seen(t).values()) > began:
                    return None
                # 不取消息的，5 秒没响应才当它答应
                most += HUNG * (doing not in TAKES)
            elif doing in KIDS or not (self.idles(t, began) or doing in TAKES and self.hidden(t) and not self.of(t, 'hide', 'gone', 'answered')):
                return None
        return most


def any_seen(told, but=None):
    return any(told.seen(t) for t in told.threads if t != but)


# 包不住的，一条一行：什么样子（从 began 开始停、没了的时候，这条线程还有没存完的）、为什么。ADR 0320 第 4 条的脚注写着
EXEMPT = [
    ('说结束的时候它的窗口开着，说完一扇也没收过，存盘不在 WM_ENDSESSION 里：真 Windows 也断（脚注三）。弹着的框也是窗口，它自己答应（脚注八）',
     lambda told, thread, began: told.left_alone(thread, began + STARTS) and not told.in_end(thread)),
    ('从来没有过窗口的程序：真 Windows 也断（脚注一）。开它的那个有过窗口、都关了藏了的，它是在替那个做事，不能断',
     lambda told, thread, began: told.windowless() and not (told.opener and told.saving(thread) and told.opener.lent_hand())),
    ('没有过窗口的线程：程序还有窗口开着的，和真 Windows 一样照窗口算；没有的，它还没开始写，和闲着的线程一样（脚注七）',
     lambda told, thread, began: not told.had_window(thread) and (any_seen(told) or not told.saving(thread))),
    ('窗口在停以前就关了、藏了，还没开始写，算几秒才写一回（feed），或者交给了别的线程；程序还有别的窗口开着：和主线程在等窗口线程的一样（脚注七）',
     lambda told, thread, began: not told.until(began + STARTS).seen(thread) and any_seen(told, thread) and not (told.saving(thread) and told.doing(thread) in SAVES[:-1])),
]
# 走以前没跟它说过结束的窗口，只有四种
UNHEARD = [
    ('用户自己按的 Cmd-Q 只问一遍，后来开的窗口问不到（脚注九）', lambda told, thread, opened, began, quit_at, forced, late: quit_at and opened > quit_at),
    ('等别的线程处理 WM_ENDSESSION 的时候开的，排在它后面，到了点还没轮到（脚注九）',
     lambda told, thread, opened, began, quit_at, forced, late: late and any(
         told.in_end(t) and told.of(t, 'told')[0][0] < opened or told.of(t, 'query') and not told.of(t, 'told') for t in told.threads)),
    ('带着秒数的停、注销、Cmd-Q，问它的时候正埋头存盘，5 秒没响应，和真 Windows 一样当它答应（脚注三）',
     lambda told, thread, opened, began, quit_at, forced, late: (forced or quit_at) and opened < began + HUNG * len(told.threads) and told.until(began + HUNG).doing(thread) not in TAKES),
    ('带着秒数的停、注销，跟这条线程说的时候它弹着 MessageBox：框的窗口过程是系统的，流水账记不到；答完以后开的不另说（脚注八）',
     lambda told, thread, opened, began, quit_at, forced, late: forced and any(began <= line[0] <= opened for line in told.of(thread, 'answered'))),
]


class Run:
    def __init__(self, base, ntdll, warm, home, case):
        self.base, self.case, self.home, self.wrong = base, case, home, []
        subprocess.run(['cp', '-cR', warm, home], check=True)
        self.stage = home + '/stage'
        os.mkdir(self.stage)
        self.file = home + '/drive_c/saved.txt'
        for name in ('.log', '.kid.log'):
            open(self.file + name, 'w').close()
        self.lines, self.ready, self.kid_died, self.timer = ([], []), threading.Event(), None, None
        self.env = dict(os.environ, KEAINIE_BASE_HOME=home, KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_STAGE=self.stage)
        self.program = subprocess.Popen([*['taskpolicy', '-b'] * case.low, base, '--ntdll-start', ntdll, 'state.exe', 'C:\\saved.txt', *case.words().split()],
                                        cwd=home + '/drive_c', env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.died, self.quit_at, self.hard_at, self.typed, self.since, self.forced = None, None, None, None, None, False
        for work in (self.watch, self.listen):
            threading.Thread(target=work, daemon=True).start()

    def watch(self):
        self.program.wait()
        self.died = time.time()

    def watch_kid(self, mac):
        while True:
            try:
                os.kill(mac, 0)
            except OSError:
                self.kid_died = time.time()
                return
            time.sleep(.02)

    def listen(self):
        """流水账：几点、第几条线程（子进程的前面有 k）、什么"""
        for line in self.program.stdout:
            part = line.decode(errors='replace').split(None, 3)
            if part == ['ready']:
                self.ready.set()
            elif len(part) >= 3:
                of_kid = part[1].startswith('k')
                self.lines[of_kid].append((int(part[0]) / 1000, int(part[1].lstrip('k')), part[2], part[3].strip() if len(part) > 3 else ''))
                if part[2] == 'pid':
                    # 子进程自己报的：开它的那个知道的可能是中间的 cmd。底座给程序的进程号是 Mac 的四倍
                    threading.Thread(target=self.watch_kid, args=(int(part[3]) // 4,), daemon=True).start()

    def gone(self, wait=0.0):
        until = time.time() + wait
        while not self.died and time.time() < until:
            time.sleep(.02)
        return bool(self.died)

    def told(self):
        return Told(self.case.threads, list(self.lines[0]), died=self.died, kid_died=self.kid_died)

    def both(self):
        """它和它开的子进程"""
        mine = self.told()
        return [mine] + [Told(self.case.kid, list(self.lines[1]), mine, self.kid_died)] * bool(self.case.kid and self.lines[1])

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
        """停一回：答的退出码、从什么时候起。查这一回有没有弄断东西、有没有干等"""
        began = time.time()
        # 两回一起停的并成一回：头一回停了以后才弹的框是在问用户
        self.since = self.since if self.case.way == 'both' and self.since else began
        self.hard_at = began if seconds else self.hard_at
        self.forced = bool(self.hard_at)
        try:
            done = subprocess.run([self.base, '--stop', *seconds], env=self.env, capture_output=True, timeout=75)
        except subprocess.TimeoutExpired:
            self.bad('停了 75 秒还不回来')
            return None, began
        code, said = done.returncode, done.stdout.decode(errors='replace')
        ended, how = time.time(), ([line.split()[0] for line in said.splitlines() if not line.startswith('asking')] or [''])[0]
        if code == 0:
            self.gone(2) or self.bad('答都停了，程序还在')
            left = subprocess.run([self.base, '--list'], env=self.env, capture_output=True).stdout.decode(errors='replace')
            not left or self.bad(f'答都停了，还有：{left}')
            self.check(began, self.quit_is_over() or self.hard_at and self.died and self.died - self.hard_at >= ENOUGH - 1)
            self.lazy(began, ended, '停了')
        elif code == 2 and not seconds:
            if self.gone() and not self.told().of(0, 'quits'):
                # 有子进程的，留着的可能是它
                self.case.kid or self.bad(f'答「{how}」，可是程序没了')
                self.check(began, self.quit_is_over())
            if how != 'refused':
                self.lazy(began, ended, f'答「{how}」')
        else:
            self.bad(f'停的退出码是 {code}：{said}')
        return code, began

    def lazy(self, began, ended, answer):
        """最后一件事做完以后，看得出没有事了，还等了多久才走、才答。按过 Cmd-Q 的给它 30 秒，不查；在后台优先级的也不查，
        看满十几眼要多久说不准（leave-states.txt 里有闲着的一格）"""
        if self.quit_at or self.case.low:
            return
        ended = min(ended, max(filter(None, (self.died, self.kid_died if self.case.kid else None)), default=ended))
        programs = [told.until(ended) for told in self.both()]
        # 程序没了也是一件事：开它的走了才说它
        last = max([began] + [line[0] for told in programs for line in told.lines] + [told.died for told in programs if told.died and told.died < ended - .1])
        there = [told for told in programs if not told.died or told.died > last]
        since = self.since or began
        most = [told.quiet(since) for told in there]
        if len(there) == 2 and there[0].awaits():
            if answer == '走':
                # 注销是 Mac 一个个程序各叫一回的，这里只叫了开它的那个，没有谁去收子进程
                return
            # 等着子进程的：先收子进程，它走了再看开它的
            most = [most[1] and there[0].quiet(since, idle_kid=True) and most[1] + 1]
        if there and None not in most and ended - last > sum(most):
            self.bad(f'没有事做了，过 {ended - last:.1f} 秒才{answer}')

    def quit_is_over(self):
        """按过 Cmd-Q、给它收尾的 30 秒到了"""
        return bool(self.quit_at and self.died and self.died - self.quit_at >= ENOUGH - 1)

    def check(self, began, late):
        """程序没了：它没做完的事是不是给弄断了。late：带着秒数、等到了点"""
        until = time.time() + 1
        while self.lines[1] and not self.kid_died and time.time() < until:
            time.sleep(.02)
        mine, *kids = self.both()
        # 等着的子进程没有事做，本该先收它：到了点把等它的结束掉的，不算等到了点
        now = [kid.until(mine.died) for kid in kids if mine.died and not (kid.died and kid.died < mine.died - 1)]
        waits = late and self.hard_at and bool(now) and mine.until(mine.died).awaits() and now[0].quiet(self.since or began) is not None
        for told in (mine, *kids):
            if told.died and not told.of(0, 'quits'):
                # 注销、Cmd-Q 到了点的只是它自己，子进程没有谁叫它走
                self.check_one(told.until(told.died), began, late and not waits if told is mine else self.hard_at and told.died - self.hard_at >= ENOUGH - 1)

    def check_one(self, told, began, late):
        who = '子进程' if told.opener else ''
        for t in told.threads:
            left = told.saving(t)
            what = f'第 {left[-1]} 份存到一半' if left else '弹着框，用户还没答' if told.box(t) else '收着尾，就要存盘' if told.will_save(t) else ''
            if what and not late and not any(rule(told, t, began) for _, rule in EXEMPT):
                self.bad(f'{who}第 {t} 条线程{what}，停了 {told.died - began:.1f} 秒，没了')
            # 开着的、在取消息的窗口，走以前要跟它说过
            for hwnd, opened in told.seen(t).items():
                since = max(opened, told.word(t)[1])
                if told.doing(t) in TAKES and told.died - max(since, began) > HUNG + 3 and not told.heard(t, hwnd) and not any(rule(told, t, opened, began, self.quit_at, self.forced, late) for _, rule in UNHEARD):
                    self.bad(f'{who}第 {t} 条线程的窗口取着消息，开了 {told.died - since:.1f} 秒，一直没跟它说要结束')
            # 打的字：以后走的，走以前要再问一遍，就在这一回停的时候打的也一样。带着秒数的只管叫停以前打的，那时候还在 WM_ENDSESSION 里的不等它
            # 问过了、还没说结束的时候打的不算：别的线程正弹着框问用户，这一扇已经答应了（脚注十一）
            asked, said = (max([line[0] for line in told.of(t, kind)], default=0) for kind in ('query', 'told'))
            if self.typed and not told.opener and not late and self.typed > max(asked, said) and self.got(told):
                # 两回一起停的，带着秒数的并进头一回，不另问
                before = self.typed < began - STARTS and not told.until(began).in_end(t) and self.case.way != 'both'
                during = not self.hard_at and self.typed < told.died - 1 and told.seen(t)
                if (before or during) and told.doing(t) in TAKES and (told.seen(t) or told.hidden(t)):
                    self.bad(f'第 {t} 条线程：用户打过字，停的时候没再问它')

    def got(self, told):
        """打的字有窗口收到了，或者那条线程正在 WM_ENDSESSION 里，出来才收"""
        then = told.until(self.typed)
        return any(told.of(t, 'key') or then.in_end(t) and then.seen(t) for t in told.threads)

    def type(self):
        self.typed = time.time()
        self.say('text a')

    def stays(self, after):
        """没停成的：10 秒以后还好好的，存着的都存完"""
        if self.case.kid and self.gone():
            # 开它的走了，留着的是子进程，在存的也要存完
            until = after + 20
            while time.time() < until and not self.kid_died and any(self.both()[-1].saving(t) for t in range(len(self.case.kid))):
                time.sleep(.3)
            return self.check(after, self.quit_is_over())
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
        waits = {t for t in told.threads if told.doing(t) in TAKES and (told.seen(t) or told.hidden(t)) and not told.left_loop(t) and not told.in_end(t)}
        # 后台优先级的，机器忙的时候好几秒才排得上号
        while waits and time.time() < asked + (20 if self.case.low else 4):
            time.sleep(.1)
            now = self.told()
            waits = {t for t in waits if now.doing(t) == told.doing(t) and not now.in_end(t) and not any(line[0] >= asked - 1 for line in now.of(t, 'pong')) and (now.seen(t) or now.hidden(t))}
        if waits and not self.gone():
            self.bad(f'没停成以后，第 {sorted(waits)[0]} 条线程的窗口收不到消息了')
        until = time.time() + 50
        while time.time() < until and not self.gone():
            now = self.told()
            if not any(now.saving(t) or now.will_save(t) and now.doing(t) not in KIDS for t in now.threads):
                return
            time.sleep(.3)
        now = self.told()
        if self.gone() and self.quit_at:
            self.check(after, self.quit_is_over())
        elif self.gone() and not now.of(0, 'quits'):
            self.bad('说了不走，存着盘的时候没了')

    def go(self):
        case = self.case
        if not self.ready.wait(60):
            return self.bad('没开起来')
        if case.click:
            self.click(case.click)
        self.gone(case.before)
        way, code, began = case.way, None, time.time()
        if case.press is not None:
            self.timer = threading.Timer(case.press, self.type)
            self.timer.start()
        if way in ('quit', 'quit-soft'):
            self.say('quit')
            self.quit_at = began
            # 没响应的线程先等 5 秒、弹框的等用户答，一条条来；处理 WM_ENDSESSION 给 30 秒（刚好在关窗口去存盘的也在这里等），完了再给 30 秒
            asks = sum(int(word.split(':')[1]) for words in case.threads for word in words if word.startswith(('ask:', 'late:', 'endfeed:')))
            self.gone(ENOUGH * 2 + HUNG * len(case.threads) + asks + 5 if way == 'quit' else case.between)
            if self.gone():
                return self.check(began, self.quit_is_over())
            if way == 'quit' and self.agreed(began):
                self.bad(f'按了 Cmd-Q，过 {time.time() - began:.0f} 秒还在')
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
            # 答完那一刻程序还在收手，注销会答「现在不行」
            self.gone(max(case.between, .5) if way == 'soft-logout' else case.between)
            if way == 'app':
                return self.stop(str(ENOUGH))
        if way in ('logout', 'soft-logout') and not self.gone():
            began = time.time()
            # 上一回说过、还在 WM_ENDSESSION 里存盘的，这回答「现在不行」
            busy = any(told.in_end(t) for told in self.both() for t in told.threads)
            self.forced = True
            self.say('logout')
            # 一条条问（弹框的等用户答），答应了再给 30 秒
            if self.gone(ENOUGH * 2 + 15):
                self.lazy(began, self.died, '走')
                return self.check(began, self.died - began >= ENOUGH - 1)
            if not busy and self.agreed(began):
                self.bad(f'注销了，过 {time.time() - began:.0f} 秒还在')
        return self.stays(time.time())

    def agreed(self, began):
        """从 began 起没有一扇窗口说不：没跟谁说过「不结束了」，也没有框还弹着、没有线程还在里面"""
        told = self.told()
        return not any(line[2] == 'kept' and line[0] >= began for line in told.lines) and not any(told.box(t) or told.in_end(t) for t in told.threads)

    def end(self):
        """收掉它，答流水账"""
        if self.timer:
            self.timer.cancel()
        subprocess.run([self.base, '--stop', '0'], env=self.env, capture_output=True, timeout=60)
        self.gone(5) or self.program.kill()
        # 没有窗口的子进程没做完，批处理的下一行不能跑。有窗口的是问过它、它答应了自己走的
        kid = Told(self.case.kid, list(self.lines[1]))
        if os.path.exists(self.file + '.next') and kid.windowless() and not kid.of(0, 'quits'):
            self.bad('子进程没做完，批处理接着跑了下一行')
        shutil.rmtree(self.home)
        return sorted([(at, str(t), kind, what) for at, t, kind, what in self.lines[0]] + [(at, f'k{t}', kind, what) for at, t, kind, what in self.lines[1]], key=lambda line: line[0])


def one(base, ntdll, warm, home, case):
    run = Run(base, ntdll, warm, home, case)
    try:
        run.go()
    except Exception as error:  # 考题自己的毛病也要看得见
        run.bad(f'考题出错：{error!r}')
    return run.wrong, run.end()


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
        case.way, click, before, between, press = sys.argv[5:10]
        case.click, case.before, case.between, case.press = click.strip('-'), float(before), float(between), None if press == '-' else float(press)
        case.threads, case.kid = ([words.split() for words in program.split('/')] if program else [] for program in f"{' '.join(sys.argv[10:])}+".split('+')[:2])
        case.low = case.threads[0][:1] == ['background']
        case.threads[0] = case.threads[0][case.low:]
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
            wrong, lines = one(base, ntdll, warm, f'{top}/{n}', case)
            with lock:
                if wrong:
                    bad.append(n)
                    print(f'不对 {n}：{case}', *(f'    {what}' for what in wrong), sep='\n')
                if wrong or sys.argv[4] == '--one':
                    start = lines[0][0] if lines else 0
                    print(*(f'      {at - start:6.2f} {t} {kind} {what}' for at, t, kind, what in lines), sep='\n', flush=True)

    workers = [threading.Thread(target=work) for _ in range(AT_ONCE)]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    shutil.rmtree(top)
    print(f'{len(cases)} 个，不对 {len(bad)} 个' + (f'：{" ".join(map(str, sorted(bad)))}' if bad else ''))
    sys.exit(bool(bad))


main()
