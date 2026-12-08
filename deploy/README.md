# Deploy ktk-schedule to production

Run this command from the local repository root.

```sh
./deploy.sh prod
```

The script builds the local `HEAD` as `kurumi` on the `server` SSH host using a Debian 13 build image. Set `BUILD_HOST` to use another SSH build host with Docker access. Commit changes locally to include them in the release. A push to GitHub is optional.

The script streams the release to `ktk-schedule@prod.service` on the `vps` SSH host. Both SSH connections use the credentials on the machine that runs the deploy command. Set `DEPLOY_HOST` to use another SSH alias with root access and the same systemd layout.

The installer rehearses database migrations on a copy, takes a pre-deploy SQLite backup, and starts the new release. If startup fails, it restores the prior binary and database. Logs are available with `ssh vps journalctl -u ktk-schedule@prod.service -n 50`.

GitHub Actions runs the Rust build, binary version check, and tests.
