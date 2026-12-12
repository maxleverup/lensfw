// D:\Codex Project\QuickLensTranslate\Translate\GoogleTranslateScript.cs
// C# / .NET 8 WPF / WebView2 JS hooks & extraction scripts for hidden Google Translate Images

using System;
using System.Text.Json;

namespace QuickLensTranslate;

internal static class GoogleTranslateScript
{
    public static string BuildTranslateUrl(string targetLanguage)
    {
        string lang = string.IsNullOrWhiteSpace(targetLanguage) ? "vi" : targetLanguage.Trim();
        return $"https://translate.google.com/?sl=auto&tl={Uri.EscapeDataString(lang)}&op=images";
    }

    public static bool IsMatchingTranslateImagesUrl(string? url, string targetLanguage)
    {
        if (string.IsNullOrWhiteSpace(url) || !Uri.TryCreate(url, UriKind.Absolute, out Uri? uri))
        {
            return false;
        }

        if (!string.Equals(uri.Host, "translate.google.com", StringComparison.OrdinalIgnoreCase))
        {
            return false;
        }

        string query = uri.Query;
        if (string.IsNullOrEmpty(query))
        {
            return false;
        }

        string? op = null;
        string? tl = null;
        foreach (string part in query.TrimStart('?').Split('&', StringSplitOptions.RemoveEmptyEntries))
        {
            int eq = part.IndexOf('=');
            if (eq <= 0) continue;
            string key = Uri.UnescapeDataString(part.Substring(0, eq));
            string val = Uri.UnescapeDataString(part.Substring(eq + 1));
            if (string.Equals(key, "op", StringComparison.OrdinalIgnoreCase)) op = val;
            else if (string.Equals(key, "tl", StringComparison.OrdinalIgnoreCase)) tl = val;
        }

        return string.Equals(op, "images", StringComparison.OrdinalIgnoreCase)
            && string.Equals(tl, targetLanguage, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>
    /// Registered via AddScriptToExecuteOnDocumentCreatedAsync so it executes BEFORE Google's scripts.
    /// Captures all image Blobs created via URL.createObjectURL and intercepts programmatic
    /// &lt;a download&gt;.click() during extraction so we capture the exact full-res translated PNG
    /// without ever writing a file to disk.
    /// </summary>
    public static string BuildDocumentInitScript() => """
        (() => {
          if (window.__qltHooksInstalled) return;
          window.__qltHooksInstalled = true;

          const state = {
            uploadTs: 0,
            inputSize: 0,
            inputBlobUrls: new Set(),
            blobs: [],
            blobMap: Object.create(null),
            captureDownloadActive: false,
            capturedDownload: null
          };
          window.__qltState = state;

          const pruneBlobs = () => {
            while (state.blobs.length > 40) {
              const evicted = state.blobs.shift();
              if (evicted && evicted.url) {
                delete state.blobMap[evicted.url];
                state.inputBlobUrls.delete(evicted.url);
              }
            }
          };

          if (typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function') {
            const origCreate = URL.createObjectURL.bind(URL);
            URL.createObjectURL = function (obj) {
              const url = origCreate(obj);
              try {
                if (obj instanceof Blob) {
                  const isInputFile = (obj instanceof File && obj.name === 'snip.png');
                  if (isInputFile) {
                    state.inputBlobUrls.add(url);
                  }
                  const entry = {
                    url,
                    blob: obj,
                    type: obj.type || '',
                    size: obj.size || 0,
                    isInputFile,
                    stale: false,
                    ts: Date.now()
                  };
                  state.blobs.push(entry);
                  state.blobMap[url] = obj;
                  pruneBlobs();
                }
              } catch (_) {}
              return url;
            };
          }

          if (typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
            const origRevoke = URL.revokeObjectURL.bind(URL);
            URL.revokeObjectURL = function (url) {
              if (state.captureDownloadActive) {
                setTimeout(() => {
                  try { origRevoke(url); } catch (_) {}
                }, 5000);
                return;
              }
              return origRevoke(url);
            };
          }

          if (typeof HTMLAnchorElement !== 'undefined' && HTMLAnchorElement.prototype) {
            const origAnchorClick = HTMLAnchorElement.prototype.click;
            HTMLAnchorElement.prototype.click = function () {
              if (state.captureDownloadActive) {
                try {
                  const href = this.getAttribute('href') || this.href || '';
                  const dl = this.getAttribute('download') || this.download || '';
                  const isDownload = this.hasAttribute('download') || !!dl || href.startsWith('blob:') || href.startsWith('data:image/');
                  if (isDownload && href) {
                    state.capturedDownload = {
                      href,
                      download: dl,
                      ts: Date.now(),
                      blob: state.blobMap[href] || null
                    };
                    return;
                  }
                } catch (_) {}
              }
              return origAnchorClick.apply(this, arguments);
            };
          }
        })();
        """;

    /// <summary>
    /// Marks all previously recorded blobs as stale right before a new PNG upload so
    /// extraction never returns an image from an earlier translation.
    /// </summary>
    public static string BuildResetUploadStateScript(int inputByteLength) => $$"""
        (() => {
          const state = window.__qltState;
          if (!state) return false;
          state.uploadTs = Date.now();
          state.inputSize = {{inputByteLength}};
          state.captureDownloadActive = false;
          state.capturedDownload = null;
          for (const b of state.blobs) {
            b.stale = true;
          }
          return true;
        })();
        """;

    /// <summary>
    /// Non-destructive CSS trimming of Google Translate top banner, mode tabs, and footer.
    /// Automatically skips and removes itself on any consent or CAPTCHA page.
    /// </summary>
    public static string BuildTrimChromeCssScript() => """
        (() => {
          const host = (location.hostname || '').toLowerCase();
          const path = (location.pathname || '').toLowerCase();
          const isGate = host.includes('consent.google')
            || host.includes('accounts.google')
            || path.includes('/sorry')
            || !!document.querySelector('iframe[src*="recaptcha"], iframe[src*="hcaptcha"], .g-recaptcha, form[action*="consent.google"]');

          const existing = document.getElementById('qlt-trim-css');
          if (isGate || host !== 'translate.google.com') {
            if (existing) existing.remove();
            return 'skipped';
          }

          if (existing) return 'present';

          const style = document.createElement('style');
          style.id = 'qlt-trim-css';
          style.textContent = `
            header#gb,
            .pGxpHc,
            nav.U0xwnf,
            nav.VlPnLc,
            footer,
            [data-probe-id="translation_history_footer_button"] {
              display: none !important;
            }
          `;
          (document.head || document.documentElement).appendChild(style);
          return 'injected';
        })();
        """;

    /// <summary>
    /// Probes live Google Translate Images DOM state, detecting consent/CAPTCHA gates,
    /// the image-specific file input, progress indicator, translated blobs/images, and result controls.
    /// </summary>
    public static string BuildPageProbeScript() => """
        (() => {
          const host = (location.hostname || '').toLowerCase();
          const path = (location.pathname || '').toLowerCase();
          const isConsentOrCaptcha =
            host.includes('consent.google') ||
            host.includes('accounts.google') ||
            path.includes('/sorry') ||
            !!document.querySelector('iframe[src*="recaptcha"], iframe[src*="hcaptcha"], .g-recaptcha, #captcha-form, form[action*="consent.google"]');

          const isVisible = (el) => {
            if (!el) return false;
            const rect = el.getBoundingClientRect();
            if (rect.width <= 0 || rect.height <= 0) return false;
            const cs = getComputedStyle(el);
            return cs.display !== 'none' && cs.visibility !== 'hidden' && cs.opacity !== '0';
          };

          const state = window.__qltState || null;
          const inputUrls = state && state.inputBlobUrls ? state.inputBlobUrls : new Set();

          const imageInput =
            document.querySelector('input[type="file"][accept*="image/png"]') ||
            document.querySelector('input[type="file"][accept*="image/jpeg"]') ||
            document.querySelector('input[type="file"][accept*="image/"]');

          const imgs = Array.from(document.querySelectorAll('img')).filter((img) => {
            const src = img.currentSrc || img.getAttribute('src') || '';
            if (!src) return false;
            if (src.includes('gstatic.com') || src.includes('google.com/images')) return false;
            const isDynamic = src.startsWith('blob:') || src.startsWith('data:image/') || src.startsWith('https://');
            if (!isDynamic) return false;
            const rect = img.getBoundingClientRect();
            return (img.naturalWidth > 20 && img.naturalHeight > 20) && (rect.width > 20 && rect.height > 20) && isVisible(img);
          });

          const nonInputDynamicImages = imgs.filter((img) => {
            const src = img.currentSrc || img.getAttribute('src') || '';
            return !inputUrls.has(src);
          });

          const canvases = Array.from(document.querySelectorAll('canvas')).filter((c) => {
            const rect = c.getBoundingClientRect();
            return c.width > 20 && c.height > 20 && rect.width > 20 && rect.height > 20 && isVisible(c);
          });

          const controls = Array.from(document.querySelectorAll('button, a, [role="button"], [role="switch"]'))
            .filter(isVisible);

          const hasSwitch = controls.some((b) =>
            b.getAttribute('role') === 'switch' ||
            (b.tagName === 'INPUT' && b.type === 'checkbox') ||
            /show original|hiển thị bản gốc|原文を表示|显示原图|원본 보기/i.test((b.getAttribute('aria-label') || '') + ' ' + (b.innerText || ''))
          );

          const hasDownloadButton = controls.some((b) => {
            const combined = ((b.getAttribute('aria-label') || '') + ' ' + (b.getAttribute('data-tooltip') || '') + ' ' + (b.innerText || '')).toLowerCase();
            return b.hasAttribute('download') ||
              combined.includes('download translation') ||
              combined.includes('tải bản dịch') ||
              combined.includes('翻訳をダウンロード') ||
              combined.includes('下载译文') ||
              combined.includes('번역 다운로드') ||
              combined.includes('descargar traducción') ||
              combined.includes('télécharger la traduction') ||
              combined.includes('übersetzung herunterladen');
          });

          const hasCopyButton = controls.some((b) => {
            const combined = ((b.getAttribute('aria-label') || '') + ' ' + (b.innerText || '')).toLowerCase();
            return combined.includes('copy text') ||
              combined.includes('sao chép văn bản') ||
              combined.includes('テキストをコピー') ||
              combined.includes('复制文字') ||
              combined.includes('텍스트 복사');
          });

          const hasClearImage = controls.some((b) => {
            const combined = ((b.getAttribute('aria-label') || '') + ' ' + (b.innerText || '')).toLowerCase();
            return combined.includes('clear image') ||
              combined.includes('xóa hình ảnh') ||
              combined.includes('画像を消去') ||
              combined.includes('清除图片') ||
              combined.includes('이미지 지우기');
          });

          const hasProgress = Array.from(document.querySelectorAll('[role="progressbar"]'))
            .some((el) => {
              if (!isVisible(el)) return false;
              if (el.getAttribute('aria-hidden') === 'true') return false;
              const rect = el.getBoundingClientRect();
              return rect.width > 10 && rect.height > 1;
            });

          const hasBlobOrDataImage = imgs.some((img) => {
            const src = img.currentSrc || img.getAttribute('src') || '';
            return src.startsWith('blob:') || src.startsWith('data:image/');
          });

          let nonInputBlobCount = 0;
          if (state && Array.isArray(state.blobs)) {
            for (const b of state.blobs) {
              if (!b.stale && !b.isInputFile && b.size > 100 && (!b.type || b.type.startsWith('image/'))) {
                nonInputBlobCount++;
              }
            }
          }

          let errorBanner = null;
          const alerts = Array.from(document.querySelectorAll('[role="alert"]')).filter(isVisible);
          for (const a of alerts) {
            const t = (a.innerText || '').trim();
            if (t.length > 0 && t.length < 300) {
              errorBanner = t;
              break;
            }
          }

          return {
            url: location.href,
            hostname: host,
            isConsentOrCaptcha,
            hasImageInput: !!imageInput,
            imageInputVisible: isVisible(imageInput),
            hasBlobOrDataImage,
            dynamicImageCount: imgs.length,
            nonInputDynamicImageCount: nonInputDynamicImages.length,
            nonInputBlobCount,
            canvasCount: canvases.length,
            hasSwitch,
            hasDownloadButton,
            hasCopyOrDownload: hasDownloadButton || hasCopyButton,
            hasClearImage,
            hasProgress,
            errorBanner
          };
        })();
        """;

    /// <summary>
    /// Attempts to click the Clear Image button if an old translated image is currently displayed.
    /// Returns true if clicked, false if not present.
    /// </summary>
    public static string BuildClearExistingImageScript() => """
        (() => {
          const isVisible = (el) => {
            if (!el) return false;
            const r = el.getBoundingClientRect();
            const cs = getComputedStyle(el);
            return r.width > 0 && r.height > 0 && cs.display !== 'none' && cs.visibility !== 'hidden';
          };

          const candidates = Array.from(document.querySelectorAll('button, [role="button"]')).filter(isVisible);
          for (const btn of candidates) {
            const label = ((btn.getAttribute('aria-label') || '') + ' ' + (btn.innerText || '')).toLowerCase();
            if (
              label.includes('clear image') ||
              label.includes('xóa hình ảnh') ||
              label.includes('画像を消去') ||
              label.includes('清除图片') ||
              label.includes('이미지 지우기')
            ) {
              btn.click();
              return true;
            }
          }
          return false;
        })();
        """;

    /// <summary>
    /// Injects the PNG bytes into Google Translate Images' live file input (accept*="image/")
    /// with ClipboardEvent paste and DragEvent drop fallbacks.
    /// </summary>
    public static string BuildUploadImageScript(string base64Png)
    {
        string serializedBase64 = JsonSerializer.Serialize(base64Png);
        return $$"""
        (() => {
          try {
            const b64 = {{serializedBase64}};
            const bin = atob(b64);
            const len = bin.length;
            const bytes = new Uint8Array(len);
            for (let i = 0; i < len; i++) {
              bytes[i] = bin.charCodeAt(i);
            }

            const blob = new Blob([bytes], { type: 'image/png' });
            const file = new File([blob], 'snip.png', { type: 'image/png', lastModified: Date.now() });

            // Primary path: exact Google Translate Images file input (NOT the Documents PDF input!)
            const input =
              document.querySelector('input[type="file"][accept*="image/png"]') ||
              document.querySelector('input[type="file"][accept*="image/jpeg"]') ||
              document.querySelector('input[type="file"][accept*="image/"]');

            if (input) {
              try { input.value = ''; } catch (_) {}
              const dt = new DataTransfer();
              dt.items.add(file);
              input.files = dt.files;
              input.dispatchEvent(new Event('input', { bubbles: true, cancelable: true }));
              input.dispatchEvent(new Event('change', { bubbles: true, cancelable: true }));
              return { ok: true, method: 'file-input', fileCount: input.files ? input.files.length : 0 };
            }

            // Fallback 1: ClipboardEvent paste
            try {
              const dtPaste = new DataTransfer();
              dtPaste.items.add(file);
              const pasteEvt = new ClipboardEvent('paste', {
                bubbles: true,
                cancelable: true,
                clipboardData: dtPaste
              });
              const target = document.activeElement || document.body || document;
              target.dispatchEvent(pasteEvt);
              document.dispatchEvent(pasteEvt);
              return { ok: true, method: 'paste-fallback', fileCount: 1 };
            } catch (_) {}

            // Fallback 2: DragEvent drop on drag-and-drop container
            const dropTarget =
              document.querySelector('[jsaction*="drop"]') ||
              document.querySelector('.pu3MFc')?.parentElement ||
              document.querySelector('main') ||
              document.body;

            if (dropTarget) {
              const dtDrop = new DataTransfer();
              dtDrop.items.add(file);
              for (const evtType of ['dragenter', 'dragover', 'drop']) {
                const evt = new DragEvent(evtType, {
                  bubbles: true,
                  cancelable: true,
                  dataTransfer: dtDrop
                });
                dropTarget.dispatchEvent(evt);
              }
              return { ok: true, method: 'drop-fallback', fileCount: 1 };
            }

            return { ok: false, method: 'none', reason: 'No image input or drop zone found' };
          } catch (err) {
            return { ok: false, method: 'error', reason: String(err && err.message ? err.message : err) };
          }
        })();
        """;
    }

    /// <summary>
    /// Asynchronously extracts the full-resolution Google-inpainted translated image bytes
    /// and posts them back via window.chrome.webview.postMessage({ type: 'qlt-image-result', requestId, ... }).
    /// Priority waterfall:
    /// 1) Intercept "Download translation" button click (zero disk download, authoritative full-res translated blob)
    /// 2) Rendered DOM &lt;img&gt; excluding the original uploaded blob URL
    /// 3) Fresh non-input Blob captured by URL.createObjectURL hook since upload
    /// 4) Rendered &lt;canvas&gt; fallback
    /// </summary>
    public static string BuildStartExtractTranslatedImageScript(string requestId)
    {
        string serializedRequestId = JsonSerializer.Serialize(requestId);
        return $$"""
        (async () => {
          const requestId = {{serializedRequestId}};
          const post = (payload) => {
            try {
              window.chrome.webview.postMessage(Object.assign({ type: 'qlt-image-result', requestId }, payload));
            } catch (_) {}
          };

          const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

          const isVisible = (el) => {
            if (!el) return false;
            const r = el.getBoundingClientRect();
            if (r.width <= 0 || r.height <= 0) return false;
            const cs = getComputedStyle(el);
            return cs.display !== 'none' && cs.visibility !== 'hidden' && cs.opacity !== '0';
          };

          const encodeUint8ToBase64 = (u8) => {
            const chunkSize = 0x8000;
            const parts = [];
            for (let i = 0; i < u8.length; i += chunkSize) {
              const sub = u8.subarray(i, Math.min(i + chunkSize, u8.length));
              parts.push(String.fromCharCode.apply(null, sub));
            }
            return btoa(parts.join(''));
          };

          const dataUrlToBlob = (dataUrl) => {
            const comma = dataUrl.indexOf(',');
            if (comma < 0) return null;
            const header = dataUrl.slice(0, comma);
            const b64 = dataUrl.slice(comma + 1);
            const mimeMatch = /data:([^;]+)/i.exec(header);
            const mime = mimeMatch ? mimeMatch[1] : 'image/png';
            const bin = atob(b64);
            const u8 = new Uint8Array(bin.length);
            for (let i = 0; i < bin.length; i++) u8[i] = bin.charCodeAt(i);
            return new Blob([u8], { type: mime });
          };

          const state = window.__qltState || {
            uploadTs: 0,
            inputSize: 0,
            inputBlobUrls: new Set(),
            blobs: [],
            blobMap: Object.create(null),
            captureDownloadActive: false,
            capturedDownload: null
          };

          const hrefToBlob = async (href) => {
            if (!href) return null;
            if (state.blobMap && state.blobMap[href]) {
              return state.blobMap[href];
            }
            if (href.startsWith('data:image/')) {
              return dataUrlToBlob(href);
            }
            try {
              const resp = await fetch(href);
              if (resp.ok) {
                return await resp.blob();
              }
            } catch (_) {}
            return null;
          };

          const imgElementToBlob = async (img) => {
            const src = img.currentSrc || img.getAttribute('src') || '';
            const direct = await hrefToBlob(src);
            if (direct && direct.size >= 64) {
              return direct;
            }
            try {
              const w = img.naturalWidth || Math.round(img.getBoundingClientRect().width);
              const h = img.naturalHeight || Math.round(img.getBoundingClientRect().height);
              if (w > 10 && h > 10) {
                const canvas = document.createElement('canvas');
                canvas.width = w;
                canvas.height = h;
                const ctx = canvas.getContext('2d');
                if (ctx) {
                  ctx.drawImage(img, 0, 0, w, h);
                  return await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
                }
              }
            } catch (_) {}
            return null;
          };

          const blobToPayload = async (blob, source, debug) => {
            if (!blob) return null;
            const buf = await blob.arrayBuffer();
            const u8 = new Uint8Array(buf);
            if (u8.length < 64) return null;
            return {
              ok: true,
              source,
              mimeType: blob.type || '',
              byteLength: u8.length,
              base64: encodeUint8ToBase64(u8),
              debug
            };
          };

          try {
            // Ensure "Show original" switch is OFF so we never grab the original view
            const switches = Array.from(document.querySelectorAll('[role="switch"], input[type="checkbox"]')).filter(isVisible);
            for (const sw of switches) {
              const label = ((sw.getAttribute('aria-label') || '') + ' ' + (sw.innerText || '')).toLowerCase();
              const isShowOrig = sw.getAttribute('role') === 'switch' || /show original|hiển thị bản gốc|原文を表示|显示原图|원본 보기/i.test(label);
              if (isShowOrig && (sw.getAttribute('aria-checked') === 'true' || sw.checked === true)) {
                sw.click();
                await sleep(200);
                break;
              }
            }

            // Priority 1: Intercept "Download translation" button (authoritative full-res Google translated PNG!)
            const controls = Array.from(document.querySelectorAll('button, a, [role="button"]')).filter(isVisible);
            const downloadBtn = controls.find((b) => {
              const combined = ((b.getAttribute('aria-label') || '') + ' ' + (b.getAttribute('data-tooltip') || '') + ' ' + (b.innerText || '')).toLowerCase();
              return b.hasAttribute('download') ||
                combined.includes('download translation') ||
                combined.includes('tải bản dịch') ||
                combined.includes('翻訳をダウンロード') ||
                combined.includes('下载译文') ||
                combined.includes('번역 다운로드') ||
                combined.includes('descargar traducción') ||
                combined.includes('télécharger la traduction') ||
                combined.includes('übersetzung herunterladen');
            });

            if (downloadBtn) {
              const directHref = downloadBtn.tagName === 'A'
                ? (downloadBtn.getAttribute('href') || downloadBtn.href || '')
                : '';
              if (directHref && (directHref.startsWith('blob:') || directHref.startsWith('data:image/'))) {
                const directBlob = await hrefToBlob(directHref);
                const payload = await blobToPayload(directBlob, 'download-anchor', 'direct-anchor-href');
                if (payload) {
                  post(payload);
                  return;
                }
              }

              const preBlobCount = state.blobs.length;
              state.capturedDownload = null;
              state.captureDownloadActive = true;
              try {
                downloadBtn.click();
                for (let i = 0; i < 25; i++) {
                  if (state.capturedDownload && state.capturedDownload.href) {
                    break;
                  }
                  if (state.blobs.length > preBlobCount) {
                    const newest = state.blobs[state.blobs.length - 1];
                    if (newest && !newest.isInputFile && newest.size >= 64) {
                      break;
                    }
                  }
                  await sleep(40);
                }
              } finally {
                state.captureDownloadActive = false;
              }

              if (state.capturedDownload) {
                const dlBlob = state.capturedDownload.blob || await hrefToBlob(state.capturedDownload.href);
                const payload = await blobToPayload(dlBlob, 'download-intercept', `dl=${state.capturedDownload.download || 'unnamed'}`);
                if (payload) {
                  post(payload);
                  return;
                }
              }

              if (state.blobs.length > preBlobCount) {
                for (let i = state.blobs.length - 1; i >= preBlobCount; i--) {
                  const b = state.blobs[i];
                  if (b && !b.isInputFile && b.size >= 64 && (!b.type || b.type.startsWith('image/'))) {
                    const payload = await blobToPayload(b.blob, 'download-blob', `type=${b.type};size=${b.size}`);
                    if (payload) {
                      post(payload);
                      return;
                    }
                  }
                }
              }
            }

            // Priority 2: Visible translated <img> in DOM (excluding original uploaded blob URL)
            const allImgs = Array.from(document.querySelectorAll('img')).filter((img) => {
              const src = img.currentSrc || img.getAttribute('src') || '';
              if (!src) return false;
              if (src.includes('gstatic.com') || src.includes('google.com/images')) return false;
              const isDynamic = src.startsWith('blob:') || src.startsWith('data:image/') || src.startsWith('https://');
              if (!isDynamic) return false;
              const r = img.getBoundingClientRect();
              return img.naturalWidth > 20 && img.naturalHeight > 20 && r.width > 20 && r.height > 20 && isVisible(img);
            });

            const nonInputImgs = allImgs.filter((img) => {
              const src = img.currentSrc || img.getAttribute('src') || '';
              return !(state.inputBlobUrls && state.inputBlobUrls.has(src));
            });

            // Prefer blob:/data: non-input images, favoring rightmost/last rendered result image
            const rankedImgs = nonInputImgs.slice().sort((a, b) => {
              const sa = a.currentSrc || a.getAttribute('src') || '';
              const sb = b.currentSrc || b.getAttribute('src') || '';
              const aLocal = (sa.startsWith('blob:') || sa.startsWith('data:image/')) ? 1 : 0;
              const bLocal = (sb.startsWith('blob:') || sb.startsWith('data:image/')) ? 1 : 0;
              if (aLocal !== bLocal) return bLocal - aLocal;

              const aSizeDiff = (state.blobMap[sa] && state.blobMap[sa].size !== state.inputSize) ? 1 : 0;
              const bSizeDiff = (state.blobMap[sb] && state.blobMap[sb].size !== state.inputSize) ? 1 : 0;
              if (aSizeDiff !== bSizeDiff) return bSizeDiff - aSizeDiff;

              const ra = a.getBoundingClientRect();
              const rb = b.getBoundingClientRect();
              return (rb.left - ra.left) || ((rb.width * rb.height) - (ra.width * ra.height));
            });

            for (const img of rankedImgs) {
              const imgBlob = await imgElementToBlob(img);
              const payload = await blobToPayload(
                imgBlob,
                'dom-img',
                `nat=${img.naturalWidth}x${img.naturalHeight};imgs=${allImgs.length};nonIn=${nonInputImgs.length}`
              );
              if (payload) {
                post(payload);
                return;
              }
            }

            // Priority 3: Fresh non-input image blob captured by URL.createObjectURL since upload
            for (let i = state.blobs.length - 1; i >= 0; i--) {
              const b = state.blobs[i];
              if (!b.stale && !b.isInputFile && b.size >= 64 && (!b.type || b.type.startsWith('image/'))) {
                const payload = await blobToPayload(b.blob, 'blob-hook', `type=${b.type};size=${b.size}`);
                if (payload) {
                  post(payload);
                  return;
                }
              }
            }

            // Priority 4: Visible <canvas> fallback
            const canvases = Array.from(document.querySelectorAll('canvas')).filter((c) => {
              const r = c.getBoundingClientRect();
              return c.width > 20 && c.height > 20 && r.width > 20 && r.height > 20 && isVisible(c);
            }).sort((a, b) => (b.width * b.height) - (a.width * a.height));

            for (const c of canvases) {
              try {
                const cBlob = await new Promise((resolve) => c.toBlob(resolve, 'image/png'));
                const payload = await blobToPayload(cBlob, 'canvas', `canvas=${c.width}x${c.height}`);
                if (payload) {
                  post(payload);
                  return;
                }
              } catch (_) {}
            }

            post({
              ok: false,
              source: 'none',
              reason: 'No translated image candidate found',
              debug: `dlBtn=${!!downloadBtn};imgs=${allImgs.length};nonIn=${nonInputImgs.length};blobs=${state.blobs.length};canvases=${canvases.length}`
            });
          } catch (err) {
            post({
              ok: false,
              source: 'error',
              reason: String(err && err.message ? err.message : err)
            });
          }
        })();
        """;
    }

    /// <summary>
    /// Starts a non-intrusive read of translated text from Google Translate's Copy Text button
    /// (temporarily intercepting clipboard writes so the user's Windows clipboard is untouched).
    /// Call BuildReadExtractedTextScript() ~180ms later to retrieve the captured string.
    /// </summary>
    public static string BuildStartExtractTranslatedTextScript() => """
        (() => {
          try {
            window.__qltExtractedText = '';
            const isVisible = (el) => {
              if (!el) return false;
              const r = el.getBoundingClientRect();
              const cs = getComputedStyle(el);
              return r.width > 0 && r.height > 0 && cs.display !== 'none' && cs.visibility !== 'hidden';
            };

            const buttons = Array.from(document.querySelectorAll('button, [role="button"]')).filter(isVisible);
            const copyBtn = buttons.find((b) => {
              const label = ((b.getAttribute('aria-label') || '') + ' ' + (b.innerText || '')).toLowerCase();
              return label.includes('copy text') ||
                label.includes('sao chép văn bản') ||
                label.includes('テキストをコピー') ||
                label.includes('复制文字') ||
                label.includes('텍스트 복사');
            });

            if (!copyBtn) return false;

            const navClip = navigator.clipboard;
            const origWriteText = navClip && typeof navClip.writeText === 'function'
              ? navClip.writeText.bind(navClip)
              : null;
            const origExec = document.execCommand ? document.execCommand.bind(document) : null;

            const onCopy = (e) => {
              if (e && e.clipboardData) {
                const data = e.clipboardData.getData('text/plain');
                if (data) window.__qltExtractedText = String(data);
              }
            };

            const restore = () => {
              document.removeEventListener('copy', onCopy, true);
              if (navClip && origWriteText) {
                try { delete navClip.writeText; } catch (_) {}
                try {
                  Object.defineProperty(navClip, 'writeText', {
                    configurable: true,
                    value: origWriteText
                  });
                } catch (_) {}
              }
              if (origExec) {
                document.execCommand = origExec;
              }
            };

            try {
              if (navClip && origWriteText) {
                Object.defineProperty(navClip, 'writeText', {
                  configurable: true,
                  value: (text) => {
                    window.__qltExtractedText = String(text || '');
                    return Promise.resolve();
                  }
                });
              }
              if (origExec) {
                document.execCommand = (cmd, ...args) => {
                  if (String(cmd).toLowerCase() === 'copy') {
                    const sel = window.getSelection ? String(window.getSelection()) : '';
                    if (sel) window.__qltExtractedText = sel;
                    const active = document.activeElement;
                    if (!window.__qltExtractedText && active && typeof active.value === 'string' && active.value) {
                      window.__qltExtractedText = active.value;
                    }
                    return true;
                  }
                  return origExec(cmd, ...args);
                };
              }
              document.addEventListener('copy', onCopy, true);
              copyBtn.click();
            } finally {
              setTimeout(restore, 120);
            }

            return true;
          } catch (_) {
            return false;
          }
        })();
        """;

    public static string BuildReadExtractedTextScript() => """
        (() => {
          const t = typeof window.__qltExtractedText === 'string' ? window.__qltExtractedText.trim() : '';
          window.__qltExtractedText = '';
          return t;
        })();
        """;
}
