# 폰에서 실행된다. 폰이 잠들면 PC의 창도 검게 꺼지므로, 잠금은 그대로 둔 채 폰을 깨우고 폰의 실제 화면만 끈다.
# droidex-keep 파일이 있으면(자동 잠금 막기) 시간이 지나 잠들기 직전에 잠그지 않고 폰의 실제 화면만 끈다.
# PC의 창이 모두 닫히면 끝나고, 폰은 원래대로 잠든다.
pid=/data/local/tmp/droidex-awake.pid
keep=/data/local/tmp/droidex-keep
old=$(cat $pid 2> /dev/null)
# 같은 스크립트가 돌고 있으면 그대로 두고, 이전 버전의 것이면 바꾼다.
if grep -qs droidex-awake /proc/$old/cmdline; then
    cmp -s /proc/$old/cmdline /proc/$$/cmdline && exit
    kill $old
fi
echo $$ > $pid
locked() { dumpsys trust | grep -m 1 deviceLocked= | grep -q deviceLocked=1; }
# 지금 쓰는 폰 화면의 번호. 플립을 접으면 안쪽 화면(0번) 대신 바깥 화면(1번)이 켜진다.
screen() { dumpsys display 2> /dev/null | awk '/^ *Display [0-9]+:/ { id = $2 + 0 } /mIsEnabled=true/ { print id; exit }'; }
# 아무 동작이 없는 키를 보내 잠들지 않게 한다. 화면 번호(-d)를 지정하면 폰이 그 화면을 앞으로 옮겨
# PC 창에서 폰 키보드가 떨어지고 한글을 입력할 수 없게 되므로, 지금 쓰고 있는 화면에 보낸다.
stay_awake() { timeout 3 input keyevent UNKNOWN; }
# 폰의 실제 화면을 끈 이유: lock(잠긴 폰을 깨움), keep(자동 잠금을 막음). 켜져 있으면 비어 있다.
dark=
while sleep 1; pgrep -f '[s]crcpy.Server' > /dev/null; do
    power=$(dumpsys power | grep -E 'mWakefulness=|mWakeLockSummary=|userActivitySummary=')
    case $power in
        *mWakefulness=Awake*) [ "$dark" ] || [ -e $keep ] && now=$(screen) ;;
        *) now=$(screen) ;;
    esac
    now=${now:-0}
    # 폰을 접거나 펴서 화면이 바뀌었으면 처음부터 다시 판단한다.
    if [ "$dark" ] && [ $now != $at ]; then
        cmd display power-reset $at
        dark=
    fi
    case $power in
        *mWakefulness=Awake*)
            if [ "$dark" = lock ]; then
                if locked; then
                    was_locked=1
                    # 잠금 화면은 몇 초 만에 꺼지므로 막는다.
                    stay_awake
                elif [ ! "$was_locked" ]; then
                    # 폰 설정 때문에 바로 잠기지 않은 경우. 잠금을 푼 것이 아니므로 화면을 켜지 않는다.
                    stay_awake
                else
                    cmd display power-reset $at
                    dark=
                fi
            elif [ ! -e $keep ]; then
                [ $dark ] && cmd display power-reset $at
                dark=
            else
                case $power in
                    # 0x2: 곧 잠들려고 화면을 어둡게 한 상태
                    *userActivitySummary=0x2*)
                        locked && continue
                        stay_awake
                        # 어두워질 때 폰이 꺼 둔 화면을 다시 켜므로 그때마다 끈다.
                        # 영상 재생처럼 앱이 화면을 켜 두고 있으면(0x2) 끄지 않는다.
                        awake=$(echo "$power" | sed -n 's/.*mWakeLockSummary=\(0x[0-9a-f]*\).*/\1/p' | head -n 1)
                        if [ $((${awake:-0} & 2)) = 0 ]; then
                            # 화면이 다시 밝아지는 도중에 끄면 무시된다.
                            sleep 1
                            cmd display power-off $now
                            dark=keep at=$now
                        fi
                        ;;
                esac
            fi
            ;;
        *)
            input keyevent WAKEUP
            if [ $dark ]; then
                # 폰을 쓰려고 전원 버튼을 누른 것이므로 화면을 켜 둔다.
                dark=
            else
                sleep 1
                # 시간이 지나 잠든 폰은 몇 초 뒤에야 잠긴다. 그 전에 깨웠으면 전원 버튼을 눌러 바로 잠근다.
                if ! locked; then
                    input keyevent POWER
                    sleep 1
                    input keyevent WAKEUP
                    sleep 1
                fi
                cmd display power-off $now
                dark=lock at=$now was_locked=
            fi
            ;;
    esac
done
# 잠기지 않은 채 화면만 꺼 둔 폰을 그대로 두지 않고 바로 재운다.
[ "$dark" = keep ] && input keyevent SLEEP
