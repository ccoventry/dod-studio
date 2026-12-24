"""Downloads what the HD scripts need into a `realesrgan` folder here:
Real-ESRGAN ncnn-vulkan (the upscaler) and the extra style models from the
Upscayl project. Safe to run again: anything already there is skipped.

usage: python setup_tools.py
"""
import hashlib, io, os, sys, urllib.error, urllib.parse, urllib.request, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
DEST = os.path.join(HERE, "realesrgan")
ZIP = ("https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/"
       "realesrgan-ncnn-vulkan-20220424-windows.zip")
ZIP_SHA256 = "abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d"
# Fixed commits, not a branch, so the files never change under the hashes
# below (#2148; the same as native/src/hd/setup.rs).
UPSCAYL = "https://raw.githubusercontent.com/upscayl/upscayl/a00d55fee90e0f9435d5eaa86e76700df8199af8/resources/models/"
CUSTOM = "https://raw.githubusercontent.com/upscayl/custom-models/4b6d2cfa59c7442af115dfc6e50fd8d7d40b96ef/models/"
MODELS = {  # style: (base URL, model file name)
    "ultrasharp": (UPSCAYL, "ultrasharp-4x"),
    "remacri": (UPSCAYL, "remacri-4x"),
    "siax": (CUSTOM, "4x_NMKD-Siax_200k"),
    "generalv3": (CUSTOM, "RealESRGAN_General_x4_v3"),
}

SHA256 = {  # model file name: its SHA-256
    "ultrasharp-4x.param": "0136ca83686809a8f17f7111f11b951e8db93610e24b7f4137c9ffe4dbc4a806",
    "ultrasharp-4x.bin": "fb3e279d40d4cddb44db4e684d59e68d0aa39852c8cc14dc3f23ccc7e6eee9c1",
    "remacri-4x.param": "859ecba5b3592ecf3e76c93bed65e9f627b5236dd696aae5a84ecf8c93ab65ce",
    "remacri-4x.bin": "a43be595c0d743314c30b50fe7ef188be0c61cc55c46ce81adb79ba4b3c3fb7a",
    "4x_NMKD-Siax_200k.param": "519bffb4912e295155d3cb5d6a29639d217ccca55f80962d8f677ef777a65b7a",
    "4x_NMKD-Siax_200k.bin": "b2abdffa30fb15be752ac681e0c0edf8b543745c33a989aadc9d7d3394dd3110",
    "RealESRGAN_General_x4_v3.param": "22174924330297357434ad21ed0af7f4b820008d2a502b492754d130d4142714",
    "RealESRGAN_General_x4_v3.bin": "85ee266b632a765a725425ba6a5620c088c8aa2939a03063b2d83b3462724cc1",
}


class HttpsOnlyRedirects(urllib.request.HTTPRedirectHandler):
    """Follows a redirect only to another https URL. urllib's own handler
    follows https to plain http, where anyone on the path could swap the
    upscaler for something else (#2188, as the app's download, #2162)."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if urllib.parse.urlsplit(newurl).scheme != "https":
            raise urllib.error.HTTPError(
                req.full_url, code, f"refused a redirect to a non-https URL: {newurl}", headers, fp)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


OPENER = urllib.request.build_opener(HttpsOnlyRedirects)


def download(url):
    """The bytes at `url`, over https only: a plain http URL, a redirect to one
    or any other failure ends the script with one line naming the URL (#2188).
    Kept apart from `fetch` so `fetch` can add its own checks around it."""
    if urllib.parse.urlsplit(url).scheme != "https":
        sys.exit(f"{url}: refused a non-https URL")
    try:
        with OPENER.open(url) as r:
            return r.read()
    except urllib.error.URLError as err:
        sys.exit(f"{url}: {err}")


def fetch(url, sha256):
    """The file at `url`, refused unless its SHA-256 is `sha256`."""
    data = download(url)
    if hashlib.sha256(data).hexdigest() != sha256:
        sys.exit(f"{url} is not the expected file (its SHA-256 differs); nothing was kept")
    return data


def main():
    exe = os.path.join(DEST, "realesrgan-ncnn-vulkan.exe")
    if os.path.exists(exe):
        print("Real-ESRGAN: already there")
    else:
        print("Real-ESRGAN: downloading (45 MB)...", flush=True)
        with zipfile.ZipFile(io.BytesIO(fetch(ZIP, ZIP_SHA256))) as z:
            z.extractall(DEST)
        if not os.path.exists(exe):
            sys.exit(f"the zip didn't contain realesrgan-ncnn-vulkan.exe; unzip it into {DEST} by hand")
        print("Real-ESRGAN: done")

    models = os.path.join(DEST, "models")
    os.makedirs(models, exist_ok=True)
    for style, (base, name) in MODELS.items():
        for ext in (".param", ".bin"):
            path = os.path.join(models, name + ext)
            if os.path.exists(path):
                continue
            print(f"{style}: downloading {name}{ext}...", flush=True)
            data = fetch(base + name + ext, SHA256[name + ext])
            with open(path, "wb") as f:
                f.write(data)
    print("\nAll set. These models have their own licences (4x-UltraSharp, for one, is\n"
          "non-commercial); check them before sharing anything you make with them.")


if __name__ == "__main__":
    main()
