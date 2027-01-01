# Go-live checklist

Tick these before the inventory holds real data: weapons with serial numbers, purchases and who lent what. Each one
closes a way to lose the data or to have it read by someone else. Kalibri can see only some of them; those show as
open tasks on the overview of an admin until they are done.

| Done | What | Why | How |
|---|---|---|---|
| ☐ | **The disk of the server is encrypted** | A stolen server or disk gives away everything that is not encrypted by the app itself: what you own, stock, prices | [Installation](Installation.md#before-you-start-encrypt-the-disk) |
| ☐ | **The recovery kit is stored away from the server** (shown on the overview until confirmed) | Without it, a lost server means unreadable serial numbers and backups nobody can open | [First steps](First-steps.md#the-recovery-kit) |
| ☐ | **The backup key is no longer on the server** (shown on the overview while `secrets/backup_identity` is there) | Who takes the server should not get the key to every backup too | [First steps](First-steps.md#delete-the-backup-key-from-the-server) |
| ☐ | **The backups are copied elsewhere**, regularly | A backup on the same disk does not survive the disk | [Backups](Backups.md#copy-the-backups-elsewhere) |
| ☐ | **A restore was tried once**, with the stored kit | Only a tried restore is a backup: it shows that the kit opens the dumps and the encrypted fields | [Backups](Backups.md#try-a-restore-once) |
| ☐ | The second factor is on for every account that can sign in from outside your home | A password alone is guessed or phished | Start page → Sicherheit; the instance requires it by default |
| ☐ | Reaching it from the phone is decided: home network, VPN or the internet, and what that exposes | Every way in is a way in for others too | [Phone](Phone.md), [Installation](Installation.md#reach-it-from-other-devices) |

Keep the kit, the copies of `backup/` and `secrets/secret_key` and `secrets/data_key` in different places: the kit
and the copies together open everything.

Then import the spreadsheets ([Import](Import.md)) or start typing.
