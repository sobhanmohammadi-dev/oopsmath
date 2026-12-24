"""Machine translation for the generators of the game: English to another language.

The texts go through the public Bing translator endpoint, whose key and token are read from
the translator page and renewed when they expire. A batch of texts is joined by a separator
line, so one request translates many texts; a batch that comes back with another number of
parts is split until every text has its own translation. The script keeps no state: the
callers save their own cache, so a stopped run continues where it left off.
"""

import html
import json
import re
import threading
import time
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor, as_completed

UA = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36"
)
SEP = "\n§§§\n"
BUDGET = 850


class Translator:
    """An open session of the translator; renews its token by itself."""

    def __init__(self):
        self.ig = ""
        self.iid = ""
        self.key = ""
        self.token = ""
        self.expires = 0.0
        self.requests = 0
        self.renew()

    def _get(self, url, data=None):
        request = urllib.request.Request(
            url,
            data=data,
            headers={
                "User-Agent": UA,
                "Accept": "*/*",
                "Content-Type": "application/x-www-form-urlencoded",
                "Referer": "https://www.bing.com/translator",
            },
        )
        with urllib.request.urlopen(request, timeout=40) as response:
            return response.read().decode("utf-8", "replace")

    def renew(self):
        page = self._get("https://www.bing.com/translator")
        self.ig = re.search(r'IG:"([^"]+)"', page).group(1)
        self.iid = re.search(r'data-iid="([^"]+)"', page).group(1)
        key, token, expires = re.search(
            r'params_AbusePreventionHelper\s*=\s*\[(\d+),"([^"]+)",(\d+)\]', page
        ).groups()
        self.key = key
        self.token = token
        self.expires = time.time() + max(120.0, int(expires) / 1000.0 - time.time() - 120.0)

    def translate(self, text, target):
        """The translation of `text` into `target` (a language code such as `fa`)."""
        for attempt in range(7):
            if time.time() > self.expires:
                try:
                    self.renew()
                except Exception:  # noqa: BLE001 - tried again below
                    time.sleep(2.0 * (attempt + 1))
                    continue
            data = urllib.parse.urlencode(
                {
                    "fromLang": "en",
                    "to": target,
                    "text": text,
                    "token": self.token,
                    "key": self.key,
                }
            ).encode()
            url = f"https://www.bing.com/ttranslatev3?isVertical=1&&IG={self.ig}&IID={self.iid}"
            try:
                body = json.loads(self._get(url, data))
                if not isinstance(body, list):
                    raise ValueError(f"the translator refused the text: {body}")
                translated = body[0]["translations"][0]["text"]
                self.requests += 1
                time.sleep(0.12)
                return html.unescape(translated)
            except Exception as error:  # noqa: BLE001 - retried, then reported
                if attempt == 6:
                    raise RuntimeError(f"translation failed: {error}") from error
                time.sleep(min(20.0, 2.0 * (attempt + 1)))
                try:
                    self.renew()
                except Exception:  # noqa: BLE001 - the next attempt reports the error
                    pass
        raise AssertionError("unreachable")


def translate_items(translator, texts, target, budget=BUDGET):
    """The translations of `texts`, in order, in as few requests as the budget permits."""
    if not texts:
        return []
    if len(texts) == 1:
        return [translator.translate(texts[0], target)]
    joined = SEP.join(texts)
    if len(joined) > budget:
        return _halves(translator, texts, target, budget)
    try:
        output = translator.translate(joined, target)
    except RuntimeError:
        if len(texts) > 1:
            return _halves(translator, texts, target, budget)
        raise
    parts = [part.strip() for part in output.split("§§§")]
    if len(parts) == len(texts):
        return parts
    return _halves(translator, texts, target, budget)


def _halves(translator, texts, target, budget):
    middle = len(texts) // 2
    while middle > 0 and middle < len(texts):
        left = translate_items(translator, texts[:middle], target, budget)
        right = translate_items(translator, texts[middle:], target, budget)
        return left + right
    return [translator.translate(text, target) for text in texts]


_local = threading.local()


def worker_translator():
    """The translator of this thread: every thread keeps its own open session."""
    translator = getattr(_local, "translator", None)
    if translator is None:
        translator = Translator()
        _local.translator = translator
    return translator


def run_parallel(tasks, workers=6, budget=BUDGET):
    """Runs the tasks (id, texts, target) at once; yields (id, translations) as they finish."""

    def work(task):
        task_id, texts, target = task
        try:
            return task_id, translate_items(worker_translator(), texts, target, budget)
        except Exception as error:  # noqa: BLE001 - reported to the caller
            print(f"batch {task_id} failed: {error}", flush=True)
            return task_id, None

    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [pool.submit(work, task) for task in tasks]
        for future in as_completed(futures):
            yield future.result()


def translate_all(translator, texts, target, budget=BUDGET, progress=None):
    """Translates many texts in batches of about `budget` characters."""
    result = []
    position = 0
    while position < len(texts):
        end = position
        size = 0
        while end < len(texts):
            length = len(texts[end]) + len(SEP)
            if end > position and size + length > budget:
                break
            size += length
            end += 1
        result.extend(translate_items(translator, texts[position:end], target, budget))
        position = end
        if progress is not None:
            progress(position, len(texts))
    return result
