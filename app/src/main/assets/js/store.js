// Local persistence: projects (JSON), media (Blobs) and imported presets, all in IndexedDB.
(function () {
  const EF = (window.EF = window.EF || {});
  let dbp;
  function db() {
    if (!dbp) dbp = new Promise((res, rej) => {
      const r = indexedDB.open('editfly', 1);
      r.onupgradeneeded = () => {
        const d = r.result;
        d.createObjectStore('projects', { keyPath: 'id' });
        d.createObjectStore('media', { keyPath: 'id' });
        d.createObjectStore('presets', { keyPath: 'id' });
      };
      r.onsuccess = () => res(r.result);
      r.onerror = () => rej(r.error);
    });
    return dbp;
  }
  function tx(store, mode, fn) {
    return db().then((d) => new Promise((res, rej) => {
      const t = d.transaction(store, mode), s = t.objectStore(store);
      const out = fn(s);
      t.oncomplete = () => res(out && 'result' in out ? out.result : out);
      t.onerror = () => rej(t.error);
      t.onabort = () => rej(t.error || new Error('Penyimpanan penuh'));
    }));
  }
  EF.store = {
    put: (store, obj) => tx(store, 'readwrite', (s) => { s.put(obj); }),
    get: (store, id) => tx(store, 'readonly', (s) => s.get(id)),
    del: (store, id) => tx(store, 'readwrite', (s) => { s.delete(id); }),
    all: (store) => tx(store, 'readonly', (s) => s.getAll()),
    // Media blobs are stored once and referenced by id from layers.
    async addMedia(blob, name) {
      const id = EF.uid();
      await this.put('media', { id, blob, name: name || '', type: blob.type });
      return id;
    },
    // Removes media no project or preset references any more.
    async gc() {
      const [ps, pr, media] = await Promise.all([this.all('projects'), this.all('presets'), this.all('media')]);
      const used = new Set();
      for (const p of ps) for (const L of p.layers) if (L.mediaId) used.add(L.mediaId);
      for (const p of pr) for (const L of p.project.layers) if (L.mediaId) used.add(L.mediaId);
      for (const m of media) if (!used.has(m.id)) await this.del('media', m.id);
    },
  };
})();
