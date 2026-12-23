#!/bin/sh
# Gemello service script for QTS (start | stop | restart | status).
CONF=/etc/config/qpkg.conf
QPKG_NAME=Gemello
QPKG_ROOT=$(/sbin/getcfg $QPKG_NAME Install_Path -f $CONF)
BIN="$QPKG_ROOT/gemello"
SETTINGS="$QPKG_ROOT/gemello.conf"
PIDFILE=/var/run/gemello.pid
LOG="$QPKG_ROOT/gemello.log"
export GEMELLO_DATA="$QPKG_ROOT/data"

[ -f "$SETTINGS" ] || /bin/cp "$QPKG_ROOT/gemello.conf.default" "$SETTINGS"
# shellcheck disable=SC1090
. "$SETTINGS"

qts_log() {
	[ -x /sbin/log_tool ] && /sbin/log_tool -t "${2:-0}" -N "Gemello" -G "Service" -a "$1" >/dev/null 2>&1
}

running() {
	[ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null
}

start() {
	ENABLED=$(/sbin/getcfg $QPKG_NAME Enable -u -d FALSE -f $CONF)
	if [ "$ENABLED" != "TRUE" ]; then
		echo "$QPKG_NAME is disabled."
		exit 1
	fi
	running && { echo "$QPKG_NAME is already running."; return 0; }
	mkdir -p "$GEMELLO_DATA"

	set -- daemon
	case "$UPDATE_POLICY" in
		auto) set -- "$@" --auto-update ;;
		off) set -- "$@" --no-update ;;
	esac
	[ -n "$UPDATE_SOURCE" ] && set -- "$@" --source "$UPDATE_SOURCE"
	[ "$ALLOW_ACTIONS" = "yes" ] && set -- "$@" --allow-actions

	if [ "$ROLE" = "hub" ]; then
		/sbin/setcfg $QPKG_NAME Web_Port "$WEB_PORT" -f $CONF
		set -- "$@" --role hub --bind "0.0.0.0:$WEB_PORT" --
		# QTS administrators signed in on this NAS skip the access key.
		if [ "$QTS_SSO" != "no" ]; then
			QTS_PORT=$(/sbin/getcfg System "Web Access Port" -d 8080)
			set -- "$@" --qts-auth "http://127.0.0.1:$QTS_PORT"
		fi
		[ "$WATCH" = "no" ] && set -- "$@" --no-watch
	else
		/sbin/setcfg $QPKG_NAME Web_Port "" -f $CONF
		set -- "$@" --role agent --bind 127.0.0.1:7462 -- \
			--bind "0.0.0.0:$AGENT_PORT" --name "$NAME" --rescan-hours "$RESCAN_HOURS"
		[ -n "$ADVERTISE" ] && set -- "$@" --advertise "$ADVERTISE"
		[ "$WATCH" = "no" ] && set -- "$@" --no-watch
		for r in $ROOTS; do
			[ -d "$r" ] && set -- "$@" --root "$r"
		done
	fi

	# Low priority: the NAS must stay responsive while scanning.
	PRIO="nice -n 10"
	command -v ionice >/dev/null 2>&1 && PRIO="$PRIO ionice -c 3"
	# shellcheck disable=SC2086
	$PRIO "$BIN" "$@" >>"$LOG" 2>&1 &
	echo $! >"$PIDFILE"

	# Hand secrets to administrators only (QTS > System Logs): the pairing
	# line of an agent, or the access key of a hub reachable from the LAN.
	(
		i=0
		while [ $i -lt 30 ]; do
			if [ "$ROLE" = "hub" ]; then
				KEY=$(grep -o 'access key: [a-z0-9]*' "$LOG" | tail -n 1 | cut -d' ' -f3)
				[ -n "$KEY" ] && { qts_log "Gemello is ready on port $WEB_PORT. Access key: $KEY"; break; }
			else
				LINE=$(grep -o 'gemello://[^ ]*' "$LOG" | tail -n 1)
				CODE=$(grep -o 'Pairing code: [A-Z0-9-]*' "$LOG" | tail -n 1 | cut -d' ' -f3)
				[ -n "$LINE" ] && { qts_log "Gemello agent ready. Pairing code: $CODE (hubs on this network list the agent), or paste: $LINE"; break; }
			fi
			sleep 1
			i=$((i + 1))
		done
	) &
	echo "$QPKG_NAME started ($ROLE)."
}

stop() {
	if running; then
		kill "$(cat "$PIDFILE")"
		i=0
		while running && [ $i -lt 25 ]; do
			sleep 1
			i=$((i + 1))
		done
		running && kill -9 "$(cat "$PIDFILE")"
	fi
	rm -f "$PIDFILE"
	echo "$QPKG_NAME stopped."
}

case "$1" in
	start) start ;;
	stop) stop ;;
	restart) stop; start ;;
	status) running && echo "running" || echo "stopped" ;;
	remove) ;;
	*)
		echo "Usage: $0 {start|stop|restart|status}"
		exit 1
		;;
esac
exit 0
