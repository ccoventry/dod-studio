"""Downloads what the HD scripts need into a `realesrgan` folder here:
Real-ESRGAN ncnn-vulkan (the upscaler) and the extra style models from the
Upscayl project. Safe to run again: anything already there is skipped.

usage: python setup_tools.py
"""
import io, os, sys, urllib.error, urllib.parse, urllib.request, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
DEST = os.path.join(HERE, "realesrgan")
ZIP = ("https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/"
       "realesrgan-ncnn-vulkan-20220424-windows.zip")
UPSCAYL = "https://raw.githubusercontent.com/upscayl/upscayl/main/resources/models/"
CUSTOM = "https://raw.githubusercontent.com/upscayl/custom-models/main/models/"
MODELS = {  # style: (base URL, model file name)
    "ultrasharp": (UPSCAYL, "ultrasharp-4x"),
    "remacri": (UPSCAYL, "remacri-4x"),
    "siax": (CUSTOM, "4x_NMKD-Siax_200k"),
    "generalv3": (CUSTOM, "RealESRGAN_General_x4_v3"),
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


def fetch(url):
    return download(url)


def main():
    exe = os.path.join(DEST, "realesrgan-ncnn-vulkan.exe")
    if os.path.exists(exe):
        print("Real-ESRGAN: already there")
    else:
        print("Real-ESRGAN: downloading (45 MB)...", flush=True)
        with zipfile.ZipFile(io.BytesIO(fetch(ZIP))) as z:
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
            data = fetch(base + name + ext)
            with open(path, "wb") as f:
                f.write(data)
    print("\nAll set. These models have their own licences (4x-UltraSharp, for one, is\n"
          "non-commercial); check them before sharing anything you make with them.")


if __name__ == "__main__":
    main()
