"""The `hw.dll` functions this project located by hand, per engine build.

Standard library only, so CI's tests can read it: `name_hw_dll.py --check`
measures a Linux-symbol map against it, and `hang_names.py` writes the hang
reporter's name table from it (`test_hang_names.py` checks the two agree).
"""

# Functions located in `hw.dll` by hand, with where each was found. Names are
# the Linux build's (`CL_Parse_Time` is `svc_time`'s handler).
KNOWN = {
    "pre": {
        "Cbuf_Init": 0x272B0,  # survey §3.1
        "CL_Disconnect": 0x17850,  # survey §2
        "CL_CheckGameDirectory": 0x1C2A0,  # game_dir_check.rs
        "CL_ParseServerMessage": 0x1D300,  # survey §7
        "CL_ParsePacketEntities": 0x12D90,  # survey §8
        "CL_PlayDemo_f": 0x105FD,  # survey §14.9 landmarks
        "CL_ViewDemo_f": 0x1093D,
        "CL_TimeDemo_f": 0x10B1D,
        "CL_ParseStaticSound": 0x1CA90,  # map_sounds.rs
        "CL_HudMessage": 0x19AB0,  # survey §7 (#677)
        "CL_Parse_Time": 0x1D930,  # svc table, survey §7
        "CL_Parse_Version": 0x1DBE0,
        "CL_Parse_Disconnect": 0x1DA30,
        "CL_Parse_StuffText": 0x1E1A0,
        "CL_Parse_LightStyle": 0x1E280,
        "ClientDLL_Key_Event": 0xB960,  # demo_console_keys.rs
        "Con_ToggleConsole_f": 0x2C690,  # demo_console_keys.rs
        "SCR_CenterPrint": 0x4BA90,  # survey §7 (#677)
        "V_ScreenShake": 0xC24E0,  # hltv_fov / view modules
        "V_CheckGamma": 0xC19B0,  # lightmap_gamma.rs
        "R_DecalInit": 0x49DA0,  # decals.rs
        "R_DecalUnlink": 0x49E80,  # decals.rs
        "R_BuildLightMap": 0x47390,  # lightmap_gamma.rs
        "Mod_LoadBrushModel": 0x41BB0,  # map_entities.rs
        "Mod_LoadEntities": 0x40A20,  # map_entities.rs
        "PM_RecursiveHullCheck": 0x6C830,  # hull_trace_guard.rs
        "PM_PlayerTraceEx": 0x6BF00,  # hull_trace_guard.rs
        "PM_HullPointContents": 0x6B810,  # hull_trace_guard.rs
        # Cross-checked by hand (`docs/goldsrc_linux_symbols.md`, "Cross-checks
        # this pass made by hand"); `CL_StopPlayback` is left out as unchecked.
        "SZ_Alloc": 0x2AC10,
        "Cbuf_AddText": 0x272E0,
        "Cbuf_AddFilteredText": 0x27350,
        "Cbuf_Execute": 0x27570,
        "Cmd_AddCommand": 0x281A0,
        "Cmd_ExecuteString": 0x286A0,
        "Host_EndGame": 0x55EA0,
        "Host_Error": 0x55F60,
        "Con_Printf": 0x2CB70,
        "CL_Record_f": 0x1010D,
    },
    "anniversary": {
        "CL_PlayDemo_f": 0x199890,  # survey §14.9 landmarks
        "CL_ViewDemo_f": 0x19C590,
        "CL_TimeDemo_f": 0x19C530,
        "CL_ParseStaticSound": 0x1A8410,
        "CL_HudMessage": 0x1A30A0,
        "ClientDLL_Key_Event": 0x1971B0,
        "Con_ToggleConsole_f": 0x1BC360,
        "SCR_CenterPrint": 0x24CDE0,
        "V_ScreenShake": 0x2322C0,
        "R_DecalInit": 0x2484D0,
        "R_DecalUnlink": 0x2492A0,
        "R_BuildLightMap": 0x247B50,
        "Mod_LoadBrushModel": 0x23F060,
        "Mod_LoadEntities": 0x23FF90,
        "PM_RecursiveHullCheck": 0x1E2540,
        "SV_RecursiveHullCheck": 0x237540,
        # Found from the pre-Anniversary ones for #1406 (evidence in
        # `docs/goldsrc_linux_symbols.md`): the only user of "cmd_text" and
        # "filteredcmd_text"; the 0x20 bytes that run the buffer body twice; the
        # wrapper that calls the "Could not execute privileged command" executor
        # with an extra 1; then their own messages.
        "Cbuf_Init": 0x1B4E70,
        "Cbuf_Execute": 0x1B4CF0,
        "Cmd_ExecuteString": 0x1B5E30,
        "Host_Error": 0x1D27C0,
        "Host_EndGame": 0x1D26E0,
        "CL_Record_f": 0x19A740,
    },
}
