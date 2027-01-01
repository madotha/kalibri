# Phone

Kalibri is made for the phone: at the range, in the shop, at the safe. It runs in the phone's browser; with HTTPS it
can also be installed like an app, with its own icon and without the browser's bars.

## Reaching the server

By default the app answers only on the server itself (`127.0.0.1`). How the phone gets there is your decision, and
each way decides who else could knock at the sign-in page:

| Way | What it needs | Installable on the phone |
|---|---|---|
| Plain HTTP at the server's private IP address, at home | `PUBLIC_URL` and `KALIBRI_BIND` in `.env`, see [Installation](Installation.md#try-it-at-an-ip-address-without-https) | No |
| HTTPS in the home network | A reverse proxy with a certificate for a name in your network | Yes |
| HTTPS through a VPN (WireGuard or similar) | As the home network, plus the VPN on the phone | Yes |
| HTTPS from the internet | A reverse proxy with a public name and certificate; the second factor stays required | Yes |

Details and examples for the proxy: [Installation](Installation.md#reach-it-from-other-devices).

### Plain HTTP at a private address

Good for trying it at home. Know what it costs: passwords, codes and the inventory cross the Wi-Fi unencrypted, other
apps on the same IP address get the sign-in cookie, and browsers refuse everything that needs a secure page: no
installing, no offline start, no copying or sharing from the page. An icon on the Home Screen is at most a bookmark.
Use it only inside your own network, and move to HTTPS before real data goes in.

### HTTPS

With a name and a certificate (your own reverse proxy, see [Installation](Installation.md#reach-it-from-other-devices)),
set `PUBLIC_URL` to exactly that address, for example `PUBLIC_URL=https://kalibri.example.com`, and run
`docker compose up -d`. Everybody signs in once more after the change.

## Install it on the phone

Over HTTPS only:

- **iPhone or iPad**: open the address in Safari, tap Share, then **Add to Home Screen**.
- **Android**: open the address in Chrome, then **Install app** (or "Add to Home screen") in the menu.

The installed app opens without the browser's bars and remembers the sign-in like the browser does. It keeps only
the app's own files on the phone, never data of the inventory: without a connection to the server it opens, but shows
nothing.

## Using it on the phone

- **Pull down** on a list or the overview to load it again, also in the installed app.
- **Diskretmodus** (the eye at the top) hides counts, prices and totals and shows weapons by their label or model
  only and hides the statistics, against looks over the shoulder at the range. It stays on, on this phone, until you switch it off.
- Serial numbers and private notes stay hidden until tapped.
- Forms keep what you typed on the phone if the page is closed before saving, never a password or a serial number.
- After an update of the server the app offers **Neu laden**.

## A lost phone

End every session of the account, so the phone is signed out, and give it a new password. For someone else's account an
admin does both with start page → Verwaltung → Benutzer → «Passwort zurücksetzen». For your own account (the app does
not offer that for yourself) use the server:

```
docker compose exec app /app/kalibri admin reset-password <username>
```

The authenticator app went with the phone: sign in with one of your recovery codes and set up the second factor
again, or have it reset (for another account: Verwaltung → Benutzer → «Zwei-Faktor-Anmeldung zurücksetzen»; or
`docker compose exec app /app/kalibri admin reset-totp <username>`).
