#!/bin/bash
# SPDX-License-Identifier: MIT
# idle.sh 的自测：拿假的「多少秒没动」，不看真键鼠、不开窗口，几秒跑完。
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d) || exit 1
trap 'rm -rf "${work:?}"' EXIT
bad=0
printf '#!/bin/bash\ncat "%s/idle"\n' "$work" > "$work/says"
chmod +x "$work/says"
printf '#!/bin/bash\ncat "%s/link" 2>/dev/null\n' "$work" > "$work/links"
chmod +x "$work/links"
export IDLE_SAYS=$work/says IDLE_LINKS=$work/links IDLE_STEP=0.1
unset IDLE_HELD
is() { [ "$2" = "$3" ] && echo "  过  $1" || { echo "  没过 $1：要 $3，是 $2"; bad=1; }; }
now() { echo "$1" > "$work/idle.new" && mv "$work/idle.new" "$work/idle"; }

now 400
IDLE_NEED=300 "$here/idle.sh" bash -c 'exit 7' 2>/dev/null; is "没人在用：跑，退出码照命令的" $? 7
now 10
IDLE_NEED=300 IDLE_WAIT=1 "$here/idle.sh" touch "$work/ran" 2>/dev/null; is "一直有人在用：没跑，答 75" $? 75
is "真的没跑" "$([ -e "$work/ran" ] && echo 跑了)" ""
now 400
echo 'named: "you are using another computer linked to this one"' > "$work/link"
IDLE_NEED=300 IDLE_WAIT=1 "$here/idle.sh" touch "$work/ran" 2>/dev/null; is "键鼠连着另一台电脑：当有人在用" $? 75
rm -f "${work:?}/link"
echo 看不懂 > "$work/idle"
IDLE_NEED=300 IDLE_WAIT=1 "$here/idle.sh" touch "$work/ran" 2>/dev/null; is "问不出来当有人在用" $? 75
now 10
IDLE_NEED=0 "$here/idle.sh" bash -c 'exit 5' 2>/dev/null; is "IDLE_NEED=0 现在就跑" $? 5
IDLE_HELD=1 IDLE_NEED=300 "$here/idle.sh" bash -c 'exit 6' 2>/dev/null; is "外面套过一道的直接跑" $? 6
(sleep 0.5; now 301) &
IDLE_NEED=300 IDLE_WAIT=20 "$here/idle.sh" touch "$work/ran" 2>/dev/null; is "等到没人了就跑" $? 0
is "真的跑了" "$([ -e "$work/ran" ] && echo 跑了)" 跑了

# 跑到一半有人来：命令和它的孩子都停，不理 TERM 的也停
now 400
cat > "$work/job" <<'JOB'
#!/bin/bash
trap '' TERM
sleep 60 &
echo "$$ $!" > "$1"
wait; sleep 60
JOB
IDLE_NEED=300 "$here/idle.sh" bash "$work/job" "$work/pids" 2>/dev/null &
outer=$!
for _ in $(seq 100); do [ -s "$work/pids" ] && break; sleep 0.05; done
now 0
wait "$outer"; is "跑到一半有人来：停掉，答 76" $? 76
read -r job child < "$work/pids"
alive() { kill -0 "$1" 2>/dev/null && echo 还在; }
is "命令停了" "$(alive "$job")" ""
is "它的孩子也停了" "$(alive "$child")" ""

# 只要变小就是动过，不管停下来看时已经过了几秒
now 400
(sleep 0.5; now 30) &
IDLE_NEED=300 "$here/idle.sh" sleep 5 2>/dev/null; is "变小了就算有人动过" $? 76

# 跑到一半连上另一台，也停
now 400
(sleep 0.5; echo 'another computer' > "$work/link") &
IDLE_NEED=300 "$here/idle.sh" sleep 5 2>/dev/null; is "跑到一半连上另一台电脑：停掉" $? 76
exit "$bad"
