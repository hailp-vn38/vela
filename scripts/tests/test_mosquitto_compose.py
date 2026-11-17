import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
MOSQUITTO = ROOT / "docker" / "mosquitto"
COMPOSE_SETS = {
    "prod": ["-f", "compose.yaml", "-f", "compose.prod.yaml"],
    "test": ["-f", "compose.test.yaml"],
    "base": ["-f", "compose.yaml"],
}


def settings(path):
    """Mosquitto config as (key, value) pairs; comments and blanks dropped."""
    pairs = []
    for line in path.read_text().splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            key, _, value = line.partition(" ")
            pairs.append((key, value.strip()))
    return pairs


@unittest.skipUnless(shutil.which("docker"), "docker CLI not installed")
class MosquittoProfileTests(unittest.TestCase):
    def model(self, environment, *profiles):
        flags = [flag for profile in profiles for flag in ("--profile", profile)]
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            for name in ("compose.yaml", "compose.prod.yaml", "compose.test.yaml"):
                shutil.copy(ROOT / name, work / name)
            (work / "docker" / "mosquitto").mkdir(parents=True)
            (work / "docker" / "secrets.env").write_text("")  # gitignored; prod env_file must exist
            for name in ("acl_file", "password_file"):
                (work / "docker" / "mosquitto" / name).write_text("")
            result = subprocess.run(
                ["docker", "compose", *flags, *COMPOSE_SETS[environment], "config", "--format", "json"],
                cwd=work, text=True, capture_output=True,
                env={"PATH": os.environ["PATH"], "HOME": os.environ.get("HOME", "")},
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_broker_is_absent_without_the_push_profile(self):
        for environment in COMPOSE_SETS:
            with self.subTest(environment=environment):
                self.assertNotIn("mosquitto", self.model(environment)["services"])

    def test_broker_joins_with_the_push_profile(self):
        for environment in COMPOSE_SETS:
            with self.subTest(environment=environment):
                self.assertIn("mosquitto", self.model(environment, "push")["services"])

    def broker_config_source(self, environment):
        volumes = self.model(environment, "push")["services"]["mosquitto"]["volumes"]
        sources = [v["source"] for v in volumes if v["target"] == "/mosquitto/config/mosquitto.conf"]
        self.assertEqual(len(sources), 1, "exactly one broker config is mounted")
        return Path(sources[0]).name

    def test_every_compose_set_mounts_a_broker_config(self):
        # Without a mounted file the image's own default configuration would run.
        self.assertEqual(self.broker_config_source("base"), "mosquitto.test.conf")
        self.assertEqual(self.broker_config_source("test"), "mosquitto.test.conf")
        self.assertEqual(self.broker_config_source("prod"), "mosquitto.prod.conf")

    def test_every_compose_set_mounts_static_password_and_acl_files(self):
        for environment in COMPOSE_SETS:
            with self.subTest(environment=environment):
                volumes = self.model(environment, "push")["services"]["mosquitto"]["volumes"]
                targets = {volume["target"] for volume in volumes}
                self.assertIn("/mosquitto/config/password_file", targets)
                self.assertIn("/mosquitto/config/acl_file", targets)

    def test_base_broker_publishes_no_port(self):
        self.assertFalse(self.model("base", "push")["services"]["mosquitto"].get("ports"))

    def test_test_broker_publishes_no_port(self):
        broker = self.model("test", "push")["services"]["mosquitto"]
        self.assertFalse(broker.get("ports"))

    def test_prod_publishes_tls_and_a_loopback_only_plain_listener(self):
        ports = self.model("prod", "push")["services"]["mosquitto"]["ports"]
        self.assertEqual([port["target"] for port in ports], [8883, 1883])
        # Plain MQTT stays on loopback until the operator sets MQTT_PLAIN_BIND for the LAN.
        self.assertEqual(ports[1]["host_ip"], "127.0.0.1")


class MosquittoConfigTests(unittest.TestCase):
    def test_both_configs_use_password_and_acl_files_without_dynamic_auth(self):
        for name in ("mosquitto.test.conf", "mosquitto.prod.conf"):
            with self.subTest(name=name):
                config = settings(MOSQUITTO / name)
                self.assertIn(("allow_anonymous", "false"), config)
                self.assertIn(("password_file", "/mosquitto/config/password_file"), config)
                self.assertIn(("acl_file", "/mosquitto/config/acl_file"), config)
                keys = {key for key, _ in config}
                self.assertFalse(any(key.startswith("auth_") for key in keys))
                self.assertNotIn("include_dir", keys)

    def test_test_config_has_a_plain_and_a_websocket_listener(self):
        listeners = [v for k, v in settings(MOSQUITTO / "mosquitto.test.conf") if k == "listener"]
        self.assertEqual(listeners, ["1883", "9001"])

    def test_prod_config_has_a_tls_listener_and_an_internal_one(self):
        prod = settings(MOSQUITTO / "mosquitto.prod.conf")
        self.assertEqual([v for k, v in prod if k == "listener"], ["8883", "1883", "9001"])
        keys = [k for k, _ in prod]
        self.assertIn("certfile", keys)
        self.assertIn("keyfile", keys)
        self.assertLess(keys.index("certfile"), keys.index("listener", keys.index("listener") + 1))

    def test_acl_separates_service_and_client_topic_directions(self):
        acl = [line.strip() for line in (MOSQUITTO / "acl_file").read_text().splitlines()
               if line.strip() and not line.strip().startswith("#")]
        self.assertEqual(acl, [
            "user vela-server",
            "topic write vela/v1/devices/+/signal",
            "topic read vela/v1/devices/+/presence",
            "user vela-device",
            "topic read vela/v1/devices/+/signal",
            "topic write vela/v1/devices/+/presence",
        ])

    def test_plugin_assets_and_host_gateway_callback_are_removed(self):
        self.assertFalse((MOSQUITTO / "auth.d").exists())
        self.assertFalse((ROOT / "scripts" / "docker" / "mqtt_auth_stub.py").exists())
        dev_compose = (ROOT / "compose.dev-push.yaml").read_text()
        self.assertNotIn("extra_hosts", dev_compose)
        self.assertNotIn("auth_plugin", (MOSQUITTO / "mosquitto.test.conf").read_text())
        self.assertNotIn("auth_plugin", (MOSQUITTO / "mosquitto.prod.conf").read_text())

    def test_default_broker_image_is_a_pinned_eclipse_mosquitto_2_release(self):
        compose = (ROOT / "compose.yaml").read_text()
        self.assertRegex(compose, r"VELA_MOSQUITTO_IMAGE:-eclipse-mosquitto:2\.\d+\.\d+")

    def test_prod_init_preserves_existing_passwords_and_password_file(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / "scripts").mkdir()
            (work / "docker" / "mosquitto").mkdir(parents=True)
            shutil.copy(ROOT / "scripts" / "prod-init.sh", work / "scripts" / "prod-init.sh")
            shutil.copy(ROOT / "docker" / "config.prod.example.toml", work / "docker" / "config.prod.example.toml")
            shutil.copy(ROOT / "docker" / "secrets.env.example", work / "docker" / "secrets.env.example")
            fake_bin = work / "bin"
            fake_bin.mkdir()
            docker_log = work / "docker.log"
            fake_docker = fake_bin / "docker"
            fake_docker.write_text(r'''#!/bin/sh
set -eu
printf '%s\n' "$*" >> "$DOCKER_LOG"
mount=
target=
for argument do
  case "$argument" in
    *:/mosquitto/config) mount=${argument%:/mosquitto/config} ;;
    /mosquitto/config/password_file*) target=${argument##*/} ;;
  esac
done
case "$*" in
  *mosquitto_passwd*)
    cat >/dev/null
    test -n "$mount" && test -n "$target"
    printf 'hashed\n' >> "$mount/$target"
    ;;
esac
''')
            fake_docker.chmod(0o755)
            env = {
                **os.environ,
                "PATH": f"{fake_bin}:{os.environ['PATH']}",
                "DOCKER_LOG": str(docker_log),
                "VOICE_PROD_DATA_DIR": str(work / "data"),
                "VOICE_PROD_MODELS_DIR": str(work / "models"),
            }

            result = subprocess.run(
                ["bash", str(work / "scripts" / "prod-init.sh")],
                cwd=work, env=env, text=True, capture_output=True, check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            secrets_file = work / "docker" / "secrets.env"
            values = {
                key: value
                for line in secrets_file.read_text().splitlines()
                if line and not line.lstrip().startswith("#")
                for key, _, value in [line.partition("=")]
            }
            broker_password = values["VOICE_DEVICE_PUSH_BROKER_PASSWORD"]
            client_password = values["VOICE_DEVICE_PUSH_CLIENT_PASSWORD"]
            self.assertTrue(broker_password)
            self.assertTrue(client_password)
            self.assertNotEqual(broker_password, client_password)
            password_file = work / "docker" / "mosquitto" / "password_file"
            self.assertTrue(password_file.is_file())
            commands = docker_log.read_text()
            self.assertEqual(commands.count("mosquitto_passwd"), 2)
            self.assertIn("vela-server", commands)
            self.assertIn("vela-device", commands)
            generated_config = (work / "docker" / "config.prod.toml").read_text()
            self.assertNotIn(broker_password, generated_config)
            self.assertNotIn(client_password, generated_config)

            password_file.write_text("existing-hash\n")
            docker_log.write_text("")
            result = subprocess.run(
                ["bash", str(work / "scripts" / "prod-init.sh")],
                cwd=work, env=env, text=True, capture_output=True, check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(password_file.read_text(), "existing-hash\n")
            self.assertEqual(docker_log.read_text(), "")
            repeated = {
                key: value
                for line in secrets_file.read_text().splitlines()
                if line and not line.lstrip().startswith("#")
                for key, _, value in [line.partition("=")]
            }
            self.assertEqual(repeated["VOICE_DEVICE_PUSH_BROKER_PASSWORD"], broker_password)
            self.assertEqual(repeated["VOICE_DEVICE_PUSH_CLIENT_PASSWORD"], client_password)


if __name__ == "__main__":
    unittest.main()
