"""Build an isolated offline smoke-test APK from panel/dist. Requires SDK 34 and JDK 17."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import zipfile

src = Path(__file__).resolve().parent
os.chdir(src)
jdk = Path(os.environ["JAVA_HOME"]) / "bin"
sdk = Path(os.environ["ANDROID_HOME"])
tools = sdk / "build-tools" / os.environ.get("BUILD_TOOLS", "34.0.0")
jar = sdk / "platforms/android-34/android.jar"
exe = ".exe" if os.name == "nt" else ""
out = src / "build"
out.mkdir(exist_ok=True)
apk = out / "render-test.apk"


def run(*args):
    subprocess.run(args, check=True)


with tempfile.TemporaryDirectory() as work:
    tmp = Path(work)
    assets = tmp / "assets"
    shutil.copytree(src / "../../panel/dist", assets)
    page = assets / "index.html"
    # No HTTP charset or meta fallback. Verify the launcher's WebView default.
    html = page.read_text("utf-8").replace('<meta charset="utf-8">', "")
    assert "</body>" in html and "charset=" not in html.lower()
    page.write_text(html.replace("</body>", '<script src="fixture.js"></script></body>'), "utf-8")
    shutil.copy(src / "fixture.js", assets)
    classes = tmp / "classes"
    classes.mkdir()
    run(jdk / ("javac"+exe), "-encoding", "UTF-8", "--release", "11", "-cp", jar, "-d", classes,
        "RenderTest.java", "../app/src/main/java/ru/ven4tools/docking/PanelSettings.java")
    d8 = ([tools / "d8"] if os.name != "nt" else
          [jdk / "java.exe", "-cp", tools / "lib/d8.jar", "com.android.tools.r8.D8"])
    run(*d8,
        "--lib", jar, "--min-api", "24", "--output", tmp, *classes.rglob("*.class"))
    raw = tmp / "raw.apk"
    run(tools / ("aapt2"+exe), "link", "-I", jar, "--manifest", "AndroidManifest.xml", "-A", assets, "-o", raw)
    with zipfile.ZipFile(raw, "a") as z:
        z.write(tmp / "classes.dex", "classes.dex")
    aligned = tmp / "aligned.apk"
    run(tools / ("zipalign"+exe), "4", raw, aligned)
    key = out / "render-test.jks"
    if not key.exists():
        run(jdk / ("keytool"+exe), "-genkeypair", "-keystore", key, "-alias", "test",
            "-storepass", "render-test", "-keypass", "render-test", "-keyalg", "RSA",
            "-dname", "CN=Offline WebView Test", "-validity", "3650")
    signer = [jdk / ("java"+exe), "-jar", tools / "lib/apksigner.jar"]
    run(*signer, "sign", "--ks", key, "--ks-pass", "pass:render-test", "--out", apk, aligned)
    run(*signer, "verify", apk)
    print(apk)
