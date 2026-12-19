# SPDX-License-Identifier: MIT
"""M6 验收（M6.sh）用的 osu!lazer 小工具，都只用 Python 自带的库：

  osu.py map <out.osz>                         自己做一张谱面：音频这里合成（120 BPM、40 秒），72 个圈；格式照 osu! wiki 的 .osu (file format) v14
  osu.py script <out> <偏移毫秒> <标记文件夹> <窗口宽> <窗口高>
                                               合成输入（KEAINIE_BASE_FAKE_INPUT）：主菜单进选歌、搜谱面、开始，照谱面时间点移鼠标、按 Z/X，
                                               结算后按 F2 存回放；和外面对时的标记文件放在标记文件夹
  osu.py sync <logs 文件夹> <标记文件夹>         看 osu! 最新的 runtime 日志：游戏时钟一开始就建 go-play，打完（进结算或失败）就退出
  osu.py replay <x.osr>                        读回放开头的成绩，格式照 osu! wiki 的 osr (file format)
"""
import glob
import io
import math
import os
import struct
import sys
import time
import wave
import zipfile

BPM, SECONDS = 120, 40
BEAT = 60.0 / BPM


def circles():
    """(第几拍, 谱面上的 x, y)：头尾各空 4 拍，绕着中间转"""
    for k in range(4, int(SECONDS / BEAT) - 4):
        a = k * 0.7
        yield k, int(256 + 150 * math.cos(a)), int(192 + 110 * math.sin(a))


def make_map(out):
    rate = 44100
    frames = bytearray()
    notes = [261.63, 329.63, 392.00, 523.25]
    for i in range(rate * SECONDS):
        t = i / rate
        k = int(t / BEAT)
        phase = t - k * BEAT
        kick = math.sin(2 * math.pi * (60 + 90 * math.exp(-phase * 30)) * phase) * math.exp(-phase * 12)
        tone = 0.25 * math.sin(2 * math.pi * notes[(k // 2) % 4] * t) * math.exp(-phase * 3)
        frames += struct.pack('<h', int(max(-1.0, min(1.0, 0.6 * kick + tone)) * 30000))
    sound = io.BytesIO()
    with wave.open(sound, 'wb') as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(bytes(frames))
    objects = [f'{x},{y},{int(k * BEAT * 1000)},{5 if i == 0 else 1},0,0:0:0:0:' for i, (k, x, y) in enumerate(circles())]
    # 血量不掉（HPDrainRate 0）、判定最宽（OverallDifficulty 0）：验收看的是输入到没到、准不准，不是手速
    osu = '\r\n'.join([
        'osu file format v14', '',
        '[General]', 'AudioFilename: audio.wav', 'AudioLeadIn: 0', 'PreviewTime: 4000', 'Countdown: 0',
        'SampleSet: Normal', 'StackLeniency: 0.7', 'Mode: 0', '',
        '[Metadata]', 'Title:Keainie Test Beat', 'TitleUnicode:Keainie Test Beat', 'Artist:Keainie',
        'ArtistUnicode:Keainie', 'Creator:Keainie', 'Version:Easy', 'Source:', 'Tags:keainie test',
        'BeatmapID:0', 'BeatmapSetID:-1', '',
        '[Difficulty]', 'HPDrainRate:0', 'CircleSize:3', 'OverallDifficulty:0', 'ApproachRate:3',
        'SliderMultiplier:1.4', 'SliderTickRate:1', '',
        '[Events]', '//Background and Video events', '',
        '[TimingPoints]', f'0,{BEAT * 1000:.1f},4,1,0,60,1,0', '',
        '[HitObjects]', *objects, ''])
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('audio.wav', sound.getvalue())
        z.writestr('Keainie - Keainie Test Beat (Keainie) [Easy].osu', osu)
    print(len(objects))


def make_script(out, offset, marks, width, height):
    def key(code):
        return [f'key {code} down', 'wait 60', f'key {code} up', 'wait 300']

    # 主菜单：回车展开按钮（游客会弹出登录面板，点下面的空白收起来，Esc 在这一层是退出），P 进 play、P 进 solo；
    # 选歌里直接打字就是搜索。Mac 键码：回车 24、P 23、K 28、E 0E、A 00、I 22、N 2D、Z 06、X 07、F2 78
    lines = ['wait 30000', *key('24'), 'wait 2000', f'click {width // 2} {int(height * 0.93)}', 'wait 1000',
             *key('23'), 'wait 1500', *key('23'), 'wait 5000']
    for code in ['28', '0e', '00', '22', '2d', '22', '0e']:
        lines += key(code)
    # 开始以后等外面看到游戏时钟起来再从 0 算（zero、at 按绝对时间，不会越积越多）
    lines += ['wait 2500', *key('24'), f'until {marks}/go-play', 'zero']
    # 谱面 512×384 放在窗口里 4:3 的那块正中，lazer 往下挪 8 个单位
    scale = min(width / 640, height / 480)
    left, top = (width - 512 * scale) / 2, (height - 384 * scale) / 2 + 8 * scale
    events = []
    for i, (k, x, y) in enumerate(circles()):
        t = int(k * BEAT * 1000) + offset
        code = '06' if i % 2 == 0 else '07'
        events += [(t - 120, f'move {round(left + scale * x)} {round(top + scale * y)}'), (t, f'key {code} down'),
                   (t + 50, f'key {code} up')]
    now = 0
    for t, what in sorted(events, key=lambda e: e[0]):
        if t > now:
            lines.append(f'at {t}')
            now = t
        lines.append(what)
    lines += ['wait 9000', f'mark {marks}/result', f'until {marks}/result.done', *key('78'), 'wait 3000',
              f'mark {marks}/saved', f'until {marks}/saved.done']
    with open(out, 'w') as f:
        f.write('\n'.join(lines) + '\n')


def sync(logs, marks):
    start = time.time()
    # 等这次启动新建的那份日志（上一次的刚写完，按修改时间分不出来）
    before = set(glob.glob(os.path.join(logs, '*.runtime.log')))
    log = None
    while time.time() - start < 120 and not log:
        found = set(glob.glob(os.path.join(logs, '*.runtime.log'))) - before
        log = max(found, key=os.path.getmtime) if found else None
        time.sleep(0.05)
    if not log:
        sys.exit('没等到 osu! 的日志')
    at, began = 0, False
    while time.time() - start < 240:
        with open(log, encoding='utf-8', errors='replace') as f:
            f.seek(at)
            text = f.read()
            at = f.tell()
        if not began and 'started via call to StartGameplayClock' in text:
            open(os.path.join(marks, 'go-play'), 'w').close()
            began = True
        if began and 'score submission' in text:
            return
        time.sleep(0.005)


def replay(path):
    data = open(path, 'rb').read()
    at = 0

    def take(fmt):
        nonlocal at
        value = struct.unpack_from('<' + fmt, data, at)[0]
        at += struct.calcsize('<' + fmt)
        return value

    def text():
        nonlocal at
        at += 1
        if data[at - 1] == 0:
            return ''
        n = shift = 0
        while True:
            c = data[at]
            at += 1
            n |= (c & 0x7F) << shift
            shift += 7
            if c < 0x80:
                break
        at += n
        return data[at - n:at].decode('utf-8')

    take('B'), take('i'), text(), text(), text()
    great, ok, meh, _geki, _katu, miss = (take('h') for _ in range(6))
    score, combo = take('i'), take('h')
    print(f'great={great} ok={ok} meh={meh} miss={miss} score={score} combo={combo}')


if __name__ == '__main__':
    what, rest = sys.argv[1], sys.argv[2:]
    if what == 'map':
        make_map(rest[0])
    elif what == 'script':
        make_script(rest[0], int(rest[1]), rest[2], int(rest[3]), int(rest[4]))
    elif what == 'sync':
        sync(rest[0], rest[1])
    elif what == 'replay':
        replay(rest[0])
    else:
        sys.exit(__doc__)
