# KPMPL Gate-to-Bill: production deployment (Windows Server)

`Start.ps1` is still the right way to run a **test PC**. Production runs on one fixed
Windows Server host. Every part runs as a Windows service, so nothing depends on
a terminal staying open, and ngrok is no longer used.

## 1. Why: replace ngrok over a mobile hotspot

The current setup (a laptop on a mobile hotspot exposed through ngrok) went offline three times. It also adds a
second proxy, and that proxy has its own request-size, timeout and interstitial behaviour:
**ngrok applies its own limits in front of the app**, so a 413 or 502 can come
from ngrok and not from KPMPL. While ngrok stays in use, retest R9-1 uploads (2 MB, 9.9 MB,
10.1 MB) through the ngrok URL, not only on localhost. Stop using ngrok once Caddy is live.

## 2. Host

- Windows Server 2019/2022 x64, wired LAN, fixed IP (e.g. `192.168.1.50`), UPS.
- Install: PostgreSQL 18 x64 (installer service `postgresql-x64-18`), Node.js 22+,
  ClamAV for Windows, Caddy (see `deploy\Caddyfile` for the xcaddy build that includes the
  rate-limit plugin), NSSM 2.24 (`C:\tools\nssm.exe`).
- Suggested layout: app `C:\kpmpl\app`, documents `D:\kpmpl\documents`,
  backups `D:\kpmpl\backup`, Caddy `C:\caddy`.
- Windows Firewall: inbound **443 and 80 only**. Block 3014 (API) and 5180 (web) from the network.
  `Serve.mjs` listens on `0.0.0.0`, so the firewall rule is what keeps the LAN off it.

## 3. Certificate (Caddy)

Copy `deploy\Caddyfile` to `C:\caddy\Caddyfile` and pick one option:

- **A. Public DNS + ACME (preferred):** an `A` record for `kpmpl.example.in` points to the site's
  public IP, with 80/443 forwarded to the host. Caddy gets and renews the certificate itself.
  If the ports must stay closed, use a DNS-challenge build.
- **B. LAN-only:** the commented `tls internal` block (or an AD CS certificate). Push Caddy's
  root CA to the client PCs by GPO. Set the system environment variable `XDG_DATA_HOME=C:\caddy\data` so the
  service keeps its CA and certificates in a known folder.

What the edge does: TLS, HSTS, COOP `same-origin`, Permissions-Policy, TRACE gets a 405, an 11 MiB body cap
(the API's own cap is a 10 MiB file + 1 MiB of multipart headroom, so the API writes the
"larger than 10 MB" message), and per-IP 429s (300/min overall, 60 per 10 s burst
on `/api`, 20/min on login/logout/health/change-password, 30/min for `/api` calls
without a cookie). `/api/*` goes directly to the API, so it sees the real client IP.
Validate the config with `caddy validate --config C:\caddy\Caddyfile`.

## 4. DataMan link (SQL Server 192.168.1.200:1433, DB `KAYGAONNew24`)

- The connection must be stable: the server on the same LAN, or a **site-to-site VPN**
  (Sophos firewall to firewall). Do not use a client VPN on a laptop. If the tunnel NATs the plant
  to one IP, all users share one rate-limit key (see the Caddyfile note).
- Use the read-only login `pravahax_readonly` only. TLS is always on (`encrypt=true`, and the
  code requires encryption).
- `DATAMAN_TRUST_CERT=1` skips certificate validation and is for testing only. In production, import the
  SQL Server certificate (or its CA) into the server's **Local Machine → Trusted Root** store
  and set `DATAMAN_TRUST_CERT=0`. The name in the certificate must match the host in the URL.
- **Expected outage behaviour:** when DataMan cannot be reached, the app keeps working. Affected screens
  show a clear "DataMan unavailable" banner and the manual fallback fields. The page
  is never a whole-page 503 or a crash. `/readyz` does not depend on DataMan, so a
  DataMan outage never causes a service restart. Test it by blocking 1433 for 5 minutes and checking
  the gate, document and QC screens.
- On a test PC, `Start.ps1` accepts an empty DataMan password to start in local/manual mode without
  attempting a SQL Server login. Health reports `dataman: "degraded"` until DataMan is configured
  and a sync succeeds. Do not retry a rejected account until the DataMan administrator confirms it is safe.

## 5. Build (the C:\cargo-target gotcha)

This machine's Cargo target directory is `C:\cargo-target`, so a release build does
**not** appear under `backend\target`:

```powershell
cd C:\kpmpl\app\backend
cargo build --release --locked --workspace        # output goes to C:\cargo-target\release
nssm stop kpmpl-api
Copy-Item C:\cargo-target\release\kpmpl-api.exe .\bin\kpmpl-api.exe -Force
nssm start kpmpl-api
cd ..\frontend; npm.cmd ci; npm.cmd run build       # then restart kpmpl-web
```

The `backend\bin\kpmpl-api.exe` shipped in the zip is stale. Always rebuild it. Check the timestamp of
`bin\kpmpl-api.exe` after copying. The copy fails if the service is still running.

## 6. Services (auto-start, auto-restart, start order)

Start order: **PostgreSQL → ClamAV (clamd) → kpmpl-api → kpmpl-web → Caddy**.

```powershell
# ClamAV (from its install folder, after editing clamd.conf / freshclam.conf)
.\freshclam.exe; .\clamd.exe --install-service; .\freshclam.exe --install-service
Set-Service clamd -StartupType Automatic; Start-Service clamd

# API
nssm install kpmpl-api C:\kpmpl\app\backend\bin\kpmpl-api.exe
nssm set kpmpl-api AppDirectory C:\kpmpl\app\backend
nssm set kpmpl-api AppEnvironmentExtra `
  "APP_ENV=production" "BIND_ADDR=127.0.0.1:3014" `
  "DATABASE_URL=postgres://kpmpl_app:<pw>@127.0.0.1:5432/kpmpl_integration" `
  "DATAMAN_DATABASE_URL=mssql://pravahax_readonly:<url-encoded pw>@192.168.1.200:1433/KAYGAONNew24?encrypt=true" `
  "DATAMAN_TRUST_CERT=0" "DOCUMENT_STORE_DIR=D:\kpmpl\documents" `
  "CLAMAV_ADDR=127.0.0.1:3310" "MAX_UPLOAD_MB=10"
nssm set kpmpl-api DependOnService postgresql-x64-18 clamd
nssm set kpmpl-api AppStdout C:\kpmpl\logs\api.log
nssm set kpmpl-api AppStderr C:\kpmpl\logs\api-error.log
nssm set kpmpl-api AppRotateFiles 1; nssm set kpmpl-api AppRotateBytes 20000000
nssm set kpmpl-api AppExit Default Restart; nssm set kpmpl-api AppRestartDelay 5000

# Web (SPA)
nssm install kpmpl-web "C:\Program Files\nodejs\node.exe" "C:\kpmpl\app\Serve.mjs 5180 3014"
nssm set kpmpl-web AppDirectory C:\kpmpl\app
nssm set kpmpl-web DependOnService kpmpl-api
nssm set kpmpl-web AppExit Default Restart

# Caddy (supports Windows services natively)
sc.exe create caddy start= auto binPath= "C:\caddy\caddy.exe run --config C:\caddy\Caddyfile --adapter caddyfile" depend= kpmpl-web
```

Restart on failure for every service, including services that NSSM does not manage:

```powershell
foreach ($s in 'postgresql-x64-18','clamd','kpmpl-api','kpmpl-web','caddy') {
  sc.exe failure $s reset= 86400 actions= restart/5000/restart/15000/restart/60000
  sc.exe config  $s start= delayed-auto
}
```

Secrets: NSSM stores the environment in the registry under
`HKLM\SYSTEM\CurrentControlSet\Services\kpmpl-api\Parameters`. Limit that key to
Administrators/SYSTEM. Use a dedicated `kpmpl_app` PostgreSQL role (not `postgres`).

First run on the new database: set `DATABASE_URL` in an admin shell, run
`kpmpl-api.exe --create-admin integration-admin` (it runs the migrations and prints a one-time
password), then `psql -f Provision-Users.sql`. To move the data from a test PC's portable cluster
(port 55434), run `pg_dump -Fc` there and `pg_restore` here, and copy its `documents` folder.

Monitoring: `GET https://kpmpl.example.in/api/v1/health` returns 200 when the DB, the document store and
ClamAV are all healthy. Alert when it fails.

## 7. Backups (off-host) and restore test

Nightly Task Scheduler job (02:00 IST), running as a backup account:

```powershell
$d = Get-Date -Format yyyyMMdd
& "C:\Program Files\PostgreSQL\18\bin\pg_dump.exe" -h 127.0.0.1 -U kpmpl_app -Fc `
  -f "D:\kpmpl\backup\db\kpmpl-$d.dump" kpmpl_integration        # password via %APPDATA%\postgresql\pgpass.conf
robocopy D:\kpmpl\backup\db \\nas01\kpmpl-backup\db /E /R:2 /W:30 /NP /LOG+:C:\kpmpl\logs\backup.log
robocopy D:\kpmpl\documents \\nas01\kpmpl-backup\documents /E /R:2 /W:30 /NP /LOG+:C:\kpmpl\logs\backup.log
# Or to the cloud: rclone sync D:\kpmpl\documents remote:kpmpl/documents; rclone copy D:\kpmpl\backup\db remote:kpmpl/db
Get-ChildItem D:\kpmpl\backup\db\*.dump | ? LastWriteTime -lt (Get-Date).AddDays(-14) | Remove-Item
```

- Retention: 14 daily copies on the host, and on the NAS/cloud 30 daily + 12 monthly. Documents use `/E` (no `/MIR`), so
  a file deleted by mistake on the host is not deleted on the NAS.
- The backup must be **off this host** (a NAS or cloud bucket in another building). A copy on the same
  server's disk does not count.
- **Restore test, monthly and before go-live:** restore the newest dump into a scratch
  DB (`createdb kpmpl_restore_test; pg_restore -d kpmpl_restore_test <dump>`), check
  row counts for users / receiving visits / document packages, open 3 PDFs from the
  NAS copy, then drop the scratch DB. Record the date and result.

## 8. Go-live checklist

- [ ] `https://kpmpl.example.in` loads with a valid certificate from a plant PC and a phone.
- [ ] Uploads of 2 MB and 9.9 MB are accepted, and 10.1 MB gets a 413 "larger than 10 MB" (R9-1).
- [ ] A burst of 150 requests gets 429s with Retry-After, and the site stays up. Login lockout still works (S7-7).
- [ ] `curl -X TRACE` returns 405. The headers include COOP and Permissions-Policy.
- [ ] Reboot the server: every service comes back in order without anyone logging in.
- [ ] Block DataMan: a banner and manual fallback appear, with no 503 page.
- [ ] The first nightly backup is on the NAS, and the restore test passed.
