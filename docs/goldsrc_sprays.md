# Player sprays in hw.dll

The engine reading behind `goldsrc-hooks/src/spray.rs` (HD sprays) and `goldsrc-hooks/src/spray_hltv.rs` (sprays in HLTV demos), from #428's offline pass (2026-10). How Studio and the console use it is in `docs/dodstudio_commands.md`; this file is the why.

Bases: pre-Anniversary `hw.dll` 0x1d00000, 25th Anniversary `hw.dll` 0x10000000. Offsets below: `+0x...` is an offset from the base (`hw+`); a bare `0x...` is an absolute address in the loaded image (base + offset: PRE `0x1d00000` and up, POST `0x10000000` and up). [verified] = read in the disassembly of both builds; [inferred] = from the leaked-engine names and structure, not re-read. `goldsrc-hooks/tools/verify_hltv_spray_offsets.py` (with `--anniversary`) checks the HLTV offsets and registers against both builds. The 25th Anniversary movies install's `hw.dll` is byte-identical to stock's.

## 1. Where a player's spray becomes a GL texture

Chain (same shape on both builds; a call per line):

| step | pre-Anniversary | 25th Anniversary | what it does [verified] |
| --- | --- | --- | --- |
| `Draw_DecalTexture(index)` | +0x2f890 | +0x1bf520 | `index < 0`: player `~index`, reads `cl.players[p].customdata.pNext` (0x250-byte records; the field at PRE 0x2f045fc / POST 0x113fda7c + p*0x250), needs `bInUse`, `pInfo` (+0x98, a `cachewad_t*`), `pBuffer` (+0x9c, the whole WAD file), then `Draw_CacheReload(pInfo, pBuffer, resource.nDownloadSize (+0x4c), nUserData1 (+0x90))`; on failure "Failed to load custom decal for player #%i:%s using default decal 0." and `Draw_CacheGet(decal_wad, 0)`. `index >= 0`: `Draw_CacheGet(decal_wad, index)` (decals.wad). `decal_wad` pointer: PRE 0x1ff571c, POST 0x104b77e0 |
| `Draw_CacheReload(wad, raw, size, picIndex)` | +0x300b0 | (inlined into +0x1bf520 and +0x1be4e0) | `pic = &wad->cache[picIndex]` (0x44-byte `cachepic_t`); if not in the cache: `COM_FileBase(pic->name)` -> `clean`, then `Draw_CacheLoadFromCustom(clean, wad, raw, size, pic)` |
| `Draw_CacheLoadFromCustom(clean, wad, raw, size, pic)` | +0x30460 | +0x1bef80 | `lump = wad->lumps[atoi(clean+3)]` (0 if `strlen(clean) < 5`); `Cache_Alloc(lump->size + wad->cacheExtra(0x20) + 1)`; `memcpy(buf + 0x20, raw + lump->filepos, lump->size)`; `Draw_ValidateCustomLogo(wad, buf, lump)`; then **`gfCustomBuild = 1`** (PRE 0x1ff5718, POST 0x104b77d8), **`szCustName = "T" + clean[0..5]`, NUL at [6]** (PRE 0x2d07500, POST 0x1124bf00); `wad->pfnCacheBuild(wad, buf)` = `Draw_MiptexTexture`; `gfCustomBuild = 0` |
| `Draw_ValidateCustomLogo(wad, buf, lump)` | +0x30280 | +0x1bf6d0 | `cacheExtra == 0x20`; width, height each 1..256 (`"Bad cached wad tex size %ux%u"`); `offsets[0] + mips + 0x28 < lump->size + cacheExtra`; `offsets[i+1] == offsets[i] + mip_i` for the four mips; palette count 0..256 (POST: `<= 256` unsigned); `offsets[3] + mip3 + 2 + 3*palsize <= size` |
| `Draw_MiptexTexture(wad, buf)` | +0x3f210 | +0x23b6c0 | `tex = buf` (`texture_t`), `mip = buf + 0x20`; `memcpy(tex->name, mip->name, 16)`; `tex->width/height = mip's`; `tex->offsets[i] = mip->offsets[i] + 0x20`; `pix = tex + offsets[0]`; `pal = pix + w*h*85/64 + 2`; **if `gfCustomBuild`: `strncpy(tex->name, szCustName, 15)`**; if `pal[255] == (0,0,255)`: **`tex->name[0] = '{'`**, `iType = 1` (TEX_TYPE_ALPHA) else **`tex->name[0] = '}'`**, `iType = 3` (ALPHA_GRADIENT) and, when custom, an existing GL texture of the same name is unloaded (PRE +0x3e970 walks the 0x54-byte `gltexture_t` table at 0x2c601e0; POST inlines the walk, table 0x10e5b740, count 0x10e5b728); then `GL_LoadTexture(tex->name, GLT_DECAL=1, w, h, pix, mipmap=1, iType, pal)` -> `GL_LoadTexture2` (PRE +0x3efa0 -> +0x3ec60; POST +0x23c0d0); `tex->gl_texturenum = result` |

The cache pic name: `CustomDecal_Init`'s per-lump loop names each lump `sprintf("%03i%02i", playernum, lumpIndex)` (PRE +0x2f930 with the format at +0x13ef80; POST uses the same format string at +0x2badf0, refs +0x1be439 and +0x1be554) [verified]. So the identifier reaching `GL_LoadTexture2` for a custom spray is **6 chars: `{` or `}` then `%03i%02i`**: player slot (0-based) and lump index (`{00100` = player 1's one lump). The validation pass at connect uses playernum -2 (`{-0200`).

What follows from it:

- The spray is a `GLT_DECAL` upload like every decals.wad decal, iType 1 (`{`, blue 255 transparent) or 3 (gradient), so the HD decal path (#729) sees it.
- Its name is per **slot**, not per player or content: the same player has a different name in every demo, and two players' sprays share a name across demos. **Key by content, never by name.**
- `texture_t` (0x48 bytes) overlaps the miptex copy at +0x20: `Draw_MiptexTexture` zeroes +0x20..+0x34 and writes offsets at +0x34..+0x44, so the lump name and header are gone by upload time. The content key is therefore MD5(w, h, mip0, palette count, palette): `spray_key` in `spray.rs`. The resource MD5 a demo and `custom.hpk` carry is over the whole WAD *file* and is not reachable at upload.
- Telling a spray from a decals.wad decal: `gfCustomBuild == 1` during the upload [verified both builds], found by a signature in `Draw_CacheLoadFromCustom` (`68 ?? ?? ?? ?? 68 ?? ?? ?? ?? C7 05 <flag> 01 00 00 00 E8`); fallback: the 6-char `{%03i%02i` name shape.
- `Draw_MiptexTexture` sets `tex->width/height` from the miptex header before the upload and `R_DecalShoot` sizes the decal from `texture_t` [inferred from #729], so a bigger GL texture draws at the spray's size.

### WAD and HPAK facts

- Team spray WADs: 112x112 `{LOGO` type 0x43, lump size 17470 = 40 + mips + 2 + 768 exactly, file 17520 (measured on the six `tempdecal_<name>.wad` team WADs in the PRE install's `dod\` and `dod\logos\`: header, 4 bytes of padding, the lump at `filepos` 16, then the directory at 17488, padded to 4, plus 32). The WAD Studio writes for a spray (`wad_bytes` in `spray.rs`) puts the lump at 12, so a 112x112 one is 17516, 4 bytes under the team files; the engine's container check accepts both. The stock 64x64 `tempdecal.wad` carries 2 pad bytes inside `lump->size`; the team WADs none.
- Container check (PRE `hw+0x2f490`): `WAD3`, exactly 1 lump, `infotableofs + 32 == size`, `disksize == size`, `filepos >= 12`, `filepos + disksize <= infotableofs`; the lump name is lowercased, its type isn't checked.
- `custom.hpk`: every entry's stored resource MD5 equals the MD5 of its WAD bytes (checked over 216 entries in #428's offline pass, with a one-off script that was not kept). Some entries carry a palette count of 0, which `Draw_ValidateCustomLogo` accepts and `GL_Upload16` ignores (it reads 768 bytes anyway: PRE +0x3e630 loops to 0x300 over the palette, POST +0x23cfa0 does the same unrolled, 128 x 6 bytes; both read in the disassembly, #1626): keyed as 256 on both sides. HPAK directory: `count`, then 144-byte entries, MD5 at +77, offset/length at +136.

## 2. HLTV: `TE_PLAYERDECAL` (112) in `CL_ParseTEnt`

`CL_ParseTEnt`: PRE +0x23dc0 (switch at +0x23de1, byte index table +0x26068, jump table +0x25f98), POST +0x1ade70 (switch +0x1ade9a, index table +0x1b0b14, jump table +0x1b0a44). Case 112 -> PRE **+0x245aa**, POST **+0x1ae834** [verified]:

```
playernum = MSG_ReadByte() - 1;  cust = (0 <= playernum < 32) ? cl.players[playernum].customdata.pNext : NULL
pos = 3 x MSG_ReadCoord(); entity = MSG_ReadShort(); decalIndex = MSG_ReadByte()
if (entity >= cl.max_edicts) Con_Printf("Decal: entity = %i")
tex = NULL
if (cust && cust->pBuffer && cust->pInfo && (cust->resource.ucFlags & RES_CUSTOM(4)) && cust->resource.type == t_decal(3) && cust->bTranslated)
    decalIndex = min(decalIndex, wad->lumpCount - 1); cust->nUserData1 = decalIndex
    tex = Draw_CacheReload(pInfo, pBuffer, nDownloadSize, decalIndex)
if (r_decals.value == 0) return
if (cust)  { if (tex) R_CustomDecalShoot(tex, playernum, entity, 0, pos, FDECAL_CUSTOM=4) }   // PRE +0x4aee0, POST +0x248140
else       { tex = (*pfnDecalTexture)(decalIndex); (*pfnDecalShoot)(tex, decalIndex, entity, 0, pos, 4) }   // via the decal function table: PRE [0x1e52eb4]/[0x1e52ebc], POST [0x1031bfbc]/[0x1031bfc4]
```

In an HLTV demo nobody has a `customdata` (no `svc_customization` is ever sent, #368's scan), so every spray takes the `else` branch with `decalIndex 0` = `{cement2`, the bullet hole.

### Why `spray_hltv.rs` needs two detours [verified, both builds]

- **The decal remembers only its index.** `R_CustomDecalShoot(tex, p, ent, 0, pos, 4)` is `R_DecalShoot_(tex, ~p, ent, 0, pos, 4, 1.0)`. Every frame the renderer calls `Draw_DecalTexture(decal->texture)` (PRE callers include +0x4b979, the surface draw, and +0x4a687 inside the shoot itself, which derefs `[eax+0x10]` with no NULL check). For `~p` that reads `cl.players[p].customdata` afresh and returns NULL + "Failed to load custom decal" when there is none. So handing `R_CustomDecalShoot` a texture is not enough: without a second hook in `Draw_DecalTexture` the shoot itself crashes. Nothing else reads `customdata` at draw time (refs to the table, PRE 0x2f045fc: +0x16f59, +0x1bd91, +0x1c001 (customization parse/clear), +0x245cc (TE), +0x2f8ac (`Draw_DecalTexture`)).
- **Frame layout at the test** (after the `r_decals` check, so a disabled `r_decals` still skips everything):
  - PRE site +0x24689 `cmp edi, esi; je +0x246b8; cmp [ebp-0x2c], esi` (7 bytes), then `je exit`. cust = edi, esi = 0 throughout, playernum [ebp-0x38], entity [ebp-0x34], decalIndex ebx, tex [ebp-0x2c] (zeroed at case start), pos [ebp-0x50]. Custom branch +0x24696, else +0x246b8.
  - POST site +0x1ae907 `test esi, esi; je +0x1ae939; test ecx, ecx` (6 bytes), then `je exit`. cust = esi, tex = **ecx** (register), playernum [ebp-0x5c], entity ebx, decalIndex edi, pos [ebp-0x10]. Custom +0x1ae913, else +0x1ae939.
  - Both branches write eax/ecx/edx before reading them (POST's custom branch reads ecx = the texture, which the stub puts there).
- **Building a `texture_t`** needs no `Draw_CacheReload` or customization list. `Draw_MiptexTexture(cachewad_t *wad, void *buf)` reads only `wad->cacheExtra` (+0x18, must be 0x20; `wad->name` only for the error) and a buffer laid out as the cache leaves it (0x20 bytes for the `texture_t`, then the lump). It copies the name from the miptex header, sets w/h/offsets, picks `{`/`}` from palette[255], and calls `GL_LoadTexture(tex, GLT_DECAL, ...)` (PRE wrapper +0x3efa0 -> +0x3ec60; POST calls `GL_LoadTexture2` +0x23c0d0 directly, 9 args), storing the texnum at `tex+0x18`. With `gfCustomBuild` 0 the name stays ours (no `szCustName` strncpy, no unload of a same-named texture).
- **`GL_LoadTexture2` dedupes by name** (PRE +0x3ec60): a same-name, same-size texture returns the existing texnum with no upload; same name, other size bumps `identifier[3]` and retries. So the module can rebuild the `texture_t` on every spray message (cheap) while the GL texture is uploaded once. Its names (`{hltvspray0001`, ...) are unique per spray content in a session and can't collide with a customization's `{%03i%02i`.
- `Draw_DecalTexture`'s first bytes (`55 8b ec 8b 4d 08`) are identical on both builds.
- The engine reuses a same-named, same-size GL texture for the rest of the session, and a POV spray's name is its slot: after changing which image a slot maps to, restart the game before checking it.
