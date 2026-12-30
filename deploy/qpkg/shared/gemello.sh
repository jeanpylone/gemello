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

	# Low priority: the NAS must stay responsive while scanning. Gemello does it
	# itself, QTS has no nice or ionice command.
	set -- daemon --low-priority
	case "$UPDATE_POLICY" in
		auto) set -- "$@" --auto-update ;;
		off) set -- "$@" --no-update ;;
	esac
	[ -n "$UPDATE_SOURCE" ] && set -- "$@" --source "$UPDATE_SOURCE"
	[ "$ALLOW_ACTIONS" = "yes" ] && set -- "$@" --allow-actions

	# "Open" in App Center: the web UI of a hub, the status page of an agent.
	/sbin/setcfg $QPKG_NAME WebUI "/" -f $CONF
	/sbin/setcfg $QPKG_NAME Web_Port "$WEB_PORT" -f $CONF
	QTS_PORT=$(/sbin/getcfg System "Web Access Port" -d 8080)

	if [ "$ROLE" = "hub" ]; then
		set -- "$@" --role hub --bind "0.0.0.0:$WEB_PORT" --
		# QTS administrators signed in on this NAS skip the access key.
		if [ "$QTS_SSO" != "no" ]; then
			set -- "$@" --qts-auth "http://127.0.0.1:$QTS_PORT"
		fi
		[ "$WATCH" = "no" ] && set -- "$@" --no-watch
	else
		set -- "$@" --role agent --bind 127.0.0.1:7462 -- \
			--bind "0.0.0.0:$AGENT_PORT" --name "$NAME" --rescan-hours "$RESCAN_HOURS" \
			--web "0.0.0.0:$WEB_PORT"
		[ "$QTS_SSO" != "no" ] && set -- "$@" --qts-auth "http://127.0.0.1:$QTS_PORT"
		[ -n "$ADVERTISE" ] && set -- "$@" --advertise "$ADVERTISE"
		[ "$WATCH" = "no" ] && set -- "$@" --no-watch
		# Settings saved on the page win over ROOTS and the others.
		SAVED="$GEMELLO_DATA/agent/agent/options.json"
		for r in $ROOTS; do
			if [ -d "$r" ]; then
				set -- "$@" --root "$r"
				FOUND=yes
			elif [ ! -f "$SAVED" ]; then
				qts_log "Folder $r does not exist: not indexed. Choose folders on Gemello's page (Open in App Center)." 1
			fi
		done
		[ -n "$FOUND" ] || [ -f "$SAVED" ] || qts_log "No folder to index: choose some on Gemello's page (Open in App Center)." 1
	fi

	# A fresh log per start: the lines looked for below are this start's.
	[ -f "$LOG" ] && mv -f "$LOG" "$LOG.old"

	"$BIN" "$@" >>"$LOG" 2>&1 &
	echo $! >"$PIDFILE"

	# Hand secrets to administrators only (QTS > System Logs): the pairing
	# line of an agent, or the access key of a hub reachable from the LAN.
	(
		i=0
		READY=
		while [ $i -lt 30 ]; do
			if [ "$ROLE" = "hub" ]; then
				KEY=$(grep -o 'access key: [a-z0-9]*' "$LOG" | tail -n 1 | cut -d' ' -f3)
				[ -n "$KEY" ] && { qts_log "Gemello is ready on port $WEB_PORT. Access key: $KEY"; READY=yes; break; }
			else
				grep -q 'agent listening on' "$LOG" && grep -q 'Hubs are approved' "$LOG" && { qts_log "Gemello agent ready. Hubs are approved on its page (Open in App Center)."; READY=yes; break; }
				LINE=$(grep -o 'gemello://[^ ]*' "$LOG" | tail -n 1)
				CODE=$(grep -o 'Pairing code: [A-Z0-9-]*' "$LOG" | tail -n 1 | cut -d' ' -f3)
				[ -n "$LINE" ] && grep -q 'agent listening on' "$LOG" && { qts_log "Gemello agent ready. Pairing code: $CODE (hubs on this network list the agent), or paste: $LINE"; READY=yes; break; }
			fi
			sleep 1
			i=$((i + 1))
		done
		if [ -z "$READY" ]; then
			# The program's own message, not the supervisor's "worker exited".
			WHY=$(grep -v '^\[gemello daemon\]' "$LOG" | grep -i -A 3 '^error' | tail -n 4 | tr -s '\n ' ' ')
			# Not even started (missing command, wrong architecture...).
			[ -n "$WHY" ] || WHY=$(tail -n 1 "$LOG")
			qts_log "Gemello did not start properly. ${WHY:-No error message.} See $LOG" 2
		fi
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
