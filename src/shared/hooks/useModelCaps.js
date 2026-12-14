// ponytail: static preview; asal memuat kemampuan model dari endpoint model dan tabel kemampuan open-sse — di mode statis tanpa request jaringan, lookup hanya dari peta yang diberikan pemakai dan lantai bawaan.

// Resolve caps from a "provider/model" string or a bare model id.
export function resolveCaps(byFull, byId, key) {
  if (!key) return null;
  if (byFull?.[key]) return byFull[key];
  const bare = key.includes("/") ? key.slice(key.indexOf("/") + 1) : key;
  if (byId?.[bare]) return byId[bare];
  // ponytail: tabel kemampuan per provider (getCapabilitiesForModel) belum terport ke JS — hasilkan lantai bawaan asal agar pemakai tidak null-check; ganti dengan tabel asal saat backend mengeksposnya.
  return {
    vision: false,
    search: false,
    reasoning: false,
    contextWindow: 200000,
    maxOutput: 64000,
  };
}

export function useModelCaps() {
  // ponytail: static preview; asal memuat peta caps lewat request dan mendengarkan event customModelChanged — di mode statis getCaps hanya menyelesaikan dari lantai bawaan tanpa timer/request.
  const getCaps = (key) => resolveCaps({}, {}, key);

  return { getCaps };
}
