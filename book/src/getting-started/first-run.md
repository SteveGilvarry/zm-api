# First run

## Start it

```bash
sudo systemctl enable --now zm-api
systemctl status zm-api
journalctl -u zm-api -f
```

## Check it responds

```bash
curl -s localhost:8080/api/v3/server/health_check
curl -s localhost:8080/api/v3/host/getVersion
```

Both are public — no token — which makes them useful as reverse-proxy health
checks. Then open `http://localhost:8080/swagger-ui` in a browser.

## Get a token

```bash
curl -s -X POST localhost:8080/api/v3/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"…"}'
```

You get back an access token (10 minutes) and a refresh token (1 hour). Send
`Authorization: Bearer <access_token>` on everything else. See
[Authentication](../guide/authentication.md).

If the account is still ZoneMinder's default `admin` / `admin`, this works only
on the server itself. From any other machine it gets a 403. Change the password
now, with the token you just got:

```bash
curl -s -X PUT localhost:8080/api/v3/me/password \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"current_password":"admin","new_password":"…"}'
```

In a container, a request from the host arrives from the bridge address, so it
counts as another machine. Run the two commands inside the container, or change
the password in ZoneMinder's own user page.

## Two things that commonly need setting

**Database.** zm-api reads `/etc/zm/zm.conf` automatically, so on a normal
single-host install there is nothing to configure. Only set `APP_DB__*` in
`/etc/zm-api/zm-api.env` if the database is somewhere else.

**CORS.** If you are serving a dashboard from a different origin than the API,
set this or the browser blocks every request:

```
APP_SERVER__ALLOWED_ORIGINS=https://zm.example.com
```

The failure is quiet — the dashboard loads and each request fails, reported
only in the browser console. zm-api logs its effective origin list at startup
and warns when it fell back to the localhost-only default, so check there
first. Not needed when both sit behind one hostname; see
[Serving a dashboard](../guide/dashboard.md).

## If live streaming does not work

zmc's per-monitor stream sockets are mode 0660, owned by ZoneMinder's account
and its `ZM_STREAM_SOCKET_GROUP`. zm-api runs as that account, so this works
without configuration. If ZoneMinder was installed after zm-api, or switched
web servers since, the account may be stale:

```bash
sudo /usr/share/zm-api/setup-instance.sh
sudo systemctl restart zm-api
```

The log says `permission denied opening stream socket …` when this is the
problem.
