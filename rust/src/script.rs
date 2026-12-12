// D:\Codex Project\QuickLensTranslate\rust\src\script.rs
// Language: Rust | File: rust/src/script.rs | Runtime: Win32 Native | Target: QuickLensTranslate

pub fn build_translate_url(target_language: &str) -> String {
    let encoded: String = target_language
        .bytes()
        .flat_map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                vec![b as char]
            }
            _ => format!("%{b:02X}").chars().collect(),
        })
        .collect();
    format!("https://translate.google.com/?sl=auto&tl={encoded}&op=images")
}

pub fn is_matching_translate_images_url(current_url: &str, target_language: &str) -> bool {
    let lower = current_url.to_ascii_lowercase();
    if !lower.contains("translate.google.") {
        return false;
    }
    if !lower.contains("op=images") {
        return false;
    }
    let needle = format!("tl={}", target_language.to_ascii_lowercase());
    lower.contains(&needle)
}

pub const DOCUMENT_INIT_SCRIPT: &str = r#"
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
"#;

pub fn build_reset_upload_state_script(input_byte_len: usize) -> String {
    format!(
        r#"
(() => {{
  window.__qltExtractedImage = null;
  window.__qltExtractedImageDone = false;
  window.__qltExtractedText = '';
  const state = window.__qltState;
  if (!state) return false;
  state.uploadTs = Date.now();
  state.inputSize = {input_byte_len};
  state.captureDownloadActive = false;
  state.capturedDownload = null;
  for (const b of state.blobs) {{
    b.stale = true;
  }}
  return true;
}})();
"#
    )
}

pub const TRIM_CHROME_CSS_SCRIPT: &str = r#"
(() => {
  const host = (location.hostname || '').toLowerCase();
  const path = (location.pathname || '').toLowerCase();
  const isGate = host.includes('consent.google')
    || host.includes('accounts.google')
    || path.includes('/sorry')
    || !!document.querySelector('iframe[src*="recaptcha"], iframe[src*="hcaptcha"], .g-recaptcha, form[action*="consent.google"]');

  const existing = document.getElementById('qlt-trim-css');
  if (isGate || !host.includes('translate.google')) {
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
"#;

pub const PAGE_PROBE_SCRIPT: &str = r#"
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

  return JSON.stringify({
    url: location.href,
    isConsentOrCaptcha,
    hasImageInput: !!imageInput,
    hasBlobOrDataImage,
    dynamicImageCount: imgs.length,
    nonInputDynamicImageCount: nonInputDynamicImages.length,
    nonInputBlobCount,
    canvasCount: canvases.length,
    hasSwitch,
    hasDownloadButton,
    hasCopyOrDownload: hasDownloadButton || hasCopyButton,
    hasClearImage,
    hasProgress
  });
})();
"#;

pub const CLEAR_EXISTING_IMAGE_SCRIPT: &str = r#"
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
"#;

pub fn build_upload_image_script(base64_png: &str) -> String {
    let b64_json = serde_json::to_string(base64_png).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"
(() => {{
  try {{
    const b64 = {b64_json};
    const bin = atob(b64);
    const len = bin.length;
    const bytes = new Uint8Array(len);
    for (let i = 0; i < len; i++) {{
      bytes[i] = bin.charCodeAt(i);
    }}

    const blob = new Blob([bytes], {{ type: 'image/png' }});
    const file = new File([blob], 'snip.png', {{ type: 'image/png', lastModified: Date.now() }});

    const input =
      document.querySelector('input[type="file"][accept*="image/png"]') ||
      document.querySelector('input[type="file"][accept*="image/jpeg"]') ||
      document.querySelector('input[type="file"][accept*="image/"]');

    if (input) {{
      try {{ input.value = ''; }} catch (_) {{}}
      const dt = new DataTransfer();
      dt.items.add(file);
      input.files = dt.files;
      input.dispatchEvent(new Event('input', {{ bubbles: true, cancelable: true }}));
      input.dispatchEvent(new Event('change', {{ bubbles: true, cancelable: true }}));
      return JSON.stringify({{ ok: true, method: 'file-input', fileCount: input.files ? input.files.length : 0 }});
    }}

    try {{
      const dtPaste = new DataTransfer();
      dtPaste.items.add(file);
      const pasteEvt = new ClipboardEvent('paste', {{
        bubbles: true,
        cancelable: true,
        clipboardData: dtPaste
      }});
      const target = document.activeElement || document.body || document;
      target.dispatchEvent(pasteEvt);
      document.dispatchEvent(pasteEvt);
      return JSON.stringify({{ ok: true, method: 'paste-fallback', fileCount: 1 }});
    }} catch (_) {{}}

    const dropTarget =
      document.querySelector('[jsaction*="drop"]') ||
      document.querySelector('.pu3MFc')?.parentElement ||
      document.querySelector('main') ||
      document.body;

    if (dropTarget) {{
      const dtDrop = new DataTransfer();
      dtDrop.items.add(file);
      for (const evtType of ['dragenter', 'dragover', 'drop']) {{
        const evt = new DragEvent(evtType, {{
          bubbles: true,
          cancelable: true,
          dataTransfer: dtDrop
        }});
        dropTarget.dispatchEvent(evt);
      }}
      return JSON.stringify({{ ok: true, method: 'drop-fallback', fileCount: 1 }});
    }}

    return JSON.stringify({{ ok: false, reason: 'no file input or drop target' }});
  }} catch (e) {{
    return JSON.stringify({{ ok: false, reason: String(e && e.message ? e.message : e) }});
  }}
}})();
"#
    )
}

pub const START_EXTRACT_TRANSLATED_IMAGE_SCRIPT: &str = r#"
(() => {
  window.__qltExtractedImage = null;
  window.__qltExtractedImageDone = false;

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const isVisible = (el) => {
    if (!el) return false;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return false;
    const cs = getComputedStyle(el);
    return cs.display !== 'none' && cs.visibility !== 'hidden' && cs.opacity !== '0';
  };

  const blobToDataUrl = (blob) => new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onloadend = () => resolve(String(reader.result || ''));
    reader.onerror = () => reject(new Error('FileReader failed'));
    reader.readAsDataURL(blob);
  });

  const dataUrlToBlob = (dataUrl) => {
    const parts = dataUrl.split(',');
    const meta = parts[0] || '';
    const b64 = parts[1] || '';
    const mimeMatch = /data:([^;]+)/.exec(meta);
    const mime = mimeMatch ? mimeMatch[1] : 'image/png';
    const bin = atob(b64);
    const u8 = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) u8[i] = bin.charCodeAt(i);
    return new Blob([u8], { type: mime });
  };

  const state = window.__qltState || {
    inputBlobUrls: new Set(),
    inputSize: 0,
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
      if (img.decode) await img.decode().catch(() => {});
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

  const post = (obj) => {
    window.__qltExtractedImage = JSON.stringify(obj);
    window.__qltExtractedImageDone = true;
  };

  (async () => {
    try {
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
          if (directBlob && directBlob.size >= 64) {
            const d = await blobToDataUrl(directBlob);
            post({ ok: true, source: 'download-anchor', dataUrl: d });
            return;
          }
        }

        const preBlobCount = state.blobs.length;
        state.capturedDownload = null;
        state.captureDownloadActive = true;
        try {
          downloadBtn.click();
          for (let i = 0; i < 25; i++) {
            if (state.capturedDownload && state.capturedDownload.href) break;
            if (state.blobs.length > preBlobCount) {
              const newest = state.blobs[state.blobs.length - 1];
              if (newest && !newest.isInputFile && newest.size >= 64) break;
            }
            await sleep(40);
          }
        } finally {
          state.captureDownloadActive = false;
        }

        if (state.capturedDownload) {
          const dlBlob = state.capturedDownload.blob || await hrefToBlob(state.capturedDownload.href);
          if (dlBlob && dlBlob.size >= 64) {
            const d = await blobToDataUrl(dlBlob);
            post({ ok: true, source: 'download-intercept', dataUrl: d });
            return;
          }
        }

        if (state.blobs.length > preBlobCount) {
          for (let i = state.blobs.length - 1; i >= preBlobCount; i--) {
            const b = state.blobs[i];
            if (b && !b.isInputFile && b.size >= 64 && (!b.type || b.type.startsWith('image/'))) {
              const d = await blobToDataUrl(b.blob);
              post({ ok: true, source: 'download-blob', dataUrl: d });
              return;
            }
          }
        }
      }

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

      const rankedImgs = nonInputImgs.slice().sort((a, b) => {
        const sa = a.currentSrc || a.getAttribute('src') || '';
        const sb = b.currentSrc || b.getAttribute('src') || '';
        const aLocal = (sa.startsWith('blob:') || sa.startsWith('data:image/')) ? 1 : 0;
        const bLocal = (sb.startsWith('blob:') || sb.startsWith('data:image/')) ? 1 : 0;
        if (aLocal !== bLocal) return bLocal - aLocal;
        const ra = a.getBoundingClientRect();
        const rb = b.getBoundingClientRect();
        return (rb.left - ra.left) || ((rb.width * rb.height) - (ra.width * ra.height));
      });

      for (const img of rankedImgs) {
        const imgBlob = await imgElementToBlob(img);
        if (imgBlob && imgBlob.size >= 64) {
          const d = await blobToDataUrl(imgBlob);
          post({ ok: true, source: 'dom-img', dataUrl: d });
          return;
        }
      }

      for (let i = state.blobs.length - 1; i >= 0; i--) {
        const b = state.blobs[i];
        if (!b.stale && !b.isInputFile && b.size >= 64 && (!b.type || b.type.startsWith('image/'))) {
          const d = await blobToDataUrl(b.blob);
          post({ ok: true, source: 'blob-hook', dataUrl: d });
          return;
        }
      }

      const canvases = Array.from(document.querySelectorAll('canvas')).filter((c) => {
        const r = c.getBoundingClientRect();
        return c.width > 20 && c.height > 20 && r.width > 20 && r.height > 20 && isVisible(c);
      }).sort((a, b) => (b.width * b.height) - (a.width * a.height));

      for (const c of canvases) {
        try {
          const cBlob = await new Promise((resolve) => c.toBlob(resolve, 'image/png'));
          if (cBlob && cBlob.size >= 64) {
            const d = await blobToDataUrl(cBlob);
            post({ ok: true, source: 'canvas', dataUrl: d });
            return;
          }
        } catch (_) {}
      }

      post({ ok: false, error: 'No translated image candidate found' });
    } catch (err) {
      post({ ok: false, error: String(err && err.message ? err.message : err) });
    }
  })();

  return 'started';
})();
"#;

pub const READ_EXTRACTED_IMAGE_SCRIPT: &str = r#"
(() => {
  if (!window.__qltExtractedImageDone) return 'pending';
  return window.__qltExtractedImage || JSON.stringify({ ok: false, error: 'empty result' });
})();
"#;

pub const START_EXTRACT_TRANSLATED_TEXT_SCRIPT: &str = r#"
(() => {
  window.__qltExtractedText = '';
  try {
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

    const onCopy = (e) => {
      if (e && e.clipboardData) {
        const data = e.clipboardData.getData('text/plain');
        if (data) window.__qltExtractedText = String(data);
      }
    };

    const restore = () => {
      document.removeEventListener('copy', onCopy, true);
      if (navClip && origWriteText) {
        try {
          Object.defineProperty(navClip, 'writeText', {
            configurable: true,
            value: origWriteText
          });
        } catch (_) {}
      }
    };

    if (navClip && origWriteText) {
      Object.defineProperty(navClip, 'writeText', {
        configurable: true,
        value: (text) => {
          window.__qltExtractedText = String(text || '');
          return Promise.resolve();
        }
      });
    }
    document.addEventListener('copy', onCopy, true);
    copyBtn.click();
    setTimeout(restore, 140);
    return true;
  } catch (_) {
    return false;
  }
})();
"#;

pub const READ_EXTRACTED_TEXT_SCRIPT: &str = r#"
(() => {
  const t = typeof window.__qltExtractedText === 'string' ? window.__qltExtractedText.trim() : '';
  return JSON.stringify({ ok: true, text: t });
})();
"#;
