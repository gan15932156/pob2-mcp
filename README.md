<p align="center">
  <img src="assets/banner.svg" alt="pob2-mcp: Claude plans your Path of Exile 2 build. Path of Building does the math." width="100%">
</p>

<p align="center">
  <img alt="Rust 1.89+" src="https://img.shields.io/badge/Rust-1.89%2B-e0762f?style=flat-square&labelColor=15100f">
  <img alt="MCP: 28 tools" src="https://img.shields.io/badge/MCP-28%20tools-e0762f?style=flat-square&labelColor=15100f">
  <img alt="Path of Building 0.27.0" src="https://img.shields.io/badge/Path%20of%20Building-0.27.0-e0762f?style=flat-square&labelColor=15100f">
  <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-e0762f?style=flat-square&labelColor=15100f">
</p>

<p align="center">
  <a href="#ติดตั้ง">ติดตั้ง</a> ·
  <a href="#ลองคุยดู">ลองคุยดู</a> ·
  <a href="#ผลจริง">ผลจริง</a> ·
  <a href="#เครื่องมือ">เครื่องมือ</a> ·
  <a href="#ข้อจำกัด">ข้อจำกัด</a>
</p>

บอก Claude ว่าอยากเล่นอะไร แล้วให้มันลง passive เลือก support และจัดไอเทมให้ โดยทุกตัวเลขมาจากเอนจินของ [Path of Building (PoE2)](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) ที่ติดตั้งอยู่ในเครื่องคุณ ไม่ใช่จากความจำของ AI

ทดสอบกับบิลด์จริงหนึ่งตัวที่เซฟจากหน้าต่าง PoB ได้ค่าสถานะตรงกันครบทั้ง **117 จาก 117 ค่า**

## ติดตั้ง

ต้องมี Windows 64 บิต, Path of Building (PoE2) และ Rust 1.89 ขึ้นไป

**1. ติดตั้งโปรแกรม**

```powershell
cargo install --locked --git https://github.com/gan15932156/pob2-mcp
```

**2. ลงทะเบียนกับ Claude Code**

```powershell
claude mcp add --scope user pob2 -- pob2-mcp
```

**3. เปิด session ใหม่** แล้วเริ่มคุยได้เลย

<details>
<summary>ใช้กับ Claude Desktop</summary>

เพิ่มใน `claude_desktop_config.json` แล้วเปิดแอปใหม่

```json
{
  "mcpServers": {
    "pob2": { "command": "C:\\Users\\<ชื่อผู้ใช้>\\.cargo\\bin\\pob2-mcp.exe" }
  }
}
```

</details>

## ลองคุยดู

> วางบิลด์ Lightning Arrow Deadeye เลเวล 92 งบกลางๆ ให้หน่อย

> โหลดบิลด์ที่ผมเซฟไว้ แล้วดูว่า 10 แต้มต่อไปควรลงตรงไหน

> ธนูคันนี้ดีกว่าที่ใส่อยู่ไหม *(แล้ววางข้อความไอเทม)*

> ทำไม DPS ผมต่ำ ไล่ให้ดูหน่อยว่าตัวเลขมาจากไหน

## ผลจริง

บิลด์ Lightning Arrow Deadeye เลเวล 92 นี้วางจากศูนย์ผ่านเครื่องมือชุดนี้ทั้งหมด ใช้เวลาราวหนึ่งนาที เริ่มจากใส่ไอเทม แล้วให้ `rank_supports` เลือก support ทีละตัวจากที่ใช้ได้ราว 280 ตัว

| Support ที่เลือก | DPS ที่เพิ่ม ณ ตอนนั้น |
| --- | ---: |
| Elemental Penetration | +59.4% |
| Hit and Run | +40.3% |
| Elemental Armament II | +24.8% |
| Elemental Focus | +24.7% |
| Charged Shots II | +20.6% |

จากนั้นใช้ `rank_passives` เดิน tree จนครบ 115 แต้ม และใช้ ascendancy ครบ 8 แต้ม

| | ก่อนเดิน tree | หลังเดิน tree |
| --- | ---: | ---: |
| DPS | 10,240 | **67,115** |
| Effective HP | 7,060 | **21,785** |

เปิดดูได้ที่ [`examples/lightning-arrow-deadeye.xml`](examples/lightning-arrow-deadeye.xml)

ตั้งแต่ Path of Building 0.27.0 รางวัลเควสต์ย้ายจากหน้า Config ไปเป็น passive ฟรีบน tree บิลด์ที่เซฟก่อนหน้านั้นจึงต้องลงรางวัลเควสต์ใหม่ ตัวเลขในหัวข้อนี้วัดบน 0.26.0

> [!NOTE]
> ตัวอย่างนี้โชว์ว่าเครื่องมือทำงานครบทั้งกระบวนการ ไม่ใช่บิลด์แนะนำ มานายังไม่พอใช้และเลือดยังน้อย

## ทำงานอย่างไร

```mermaid
flowchart TB
    C["Claude"] <-->|"MCP"| S["pob2-mcp"]
    S <--> B["ไฟล์บิลด์ของคุณ"]
    S <--> L["เอนจินและข้อมูลเกมของ PoB<br/>รันด้วย LuaJIT ที่มากับ PoB"]
```

- **ไม่ได้เขียนสูตรใหม่** เซิร์ฟเวอร์รันโค้ดของ PoB โดยตรงแบบไม่เปิดหน้าต่าง เมื่อ PoB อัปเดต ข้อมูลเกมก็อัปเดตตาม
- **ลองก่อนได้** ทุกการแก้ไขบอกค่าก่อนและหลัง ใส่ `preview` เพื่อดูผลโดยไม่แก้จริง และ `undo` ได้
- **พลาดแล้วไม่พัง** ถ้าคำสั่งไหนผิด บิลด์จะกลับไปเป็นเหมือนก่อนสั่ง

### ไฟล์ของคุณ

- เขียนไฟล์เฉพาะตอนสั่ง `save_build` ไม่ทับของเดิมนอกจากจะสั่ง และถ้าทับจะเก็บของเดิมเป็น `.xml.bak`
- ไม่อ่านและไม่เขียน `Settings.xml` ของ PoB
- ต่อเน็ตเฉพาะตอนสั่งโหลดบิลด์จากลิงก์

> [!WARNING]
> ถ้าเปิดบิลด์เดียวกันค้างไว้ใน PoB ให้เปิดใหม่หลัง Claude บันทึก ไม่อย่างนั้นการกดเซฟใน PoB จะทับงานของ Claude

## เครื่องมือ

| กลุ่ม | เครื่องมือ |
| --- | --- |
| **บิลด์** | `list_builds` `load_build` `new_build` `save_build` `export_code` `get_build` `set_character` `undo` |
| **ค่าสถานะ** | `get_stats` `explain_stat` |
| **Passive tree** | `search_passives` `rank_passives` `allocate_passives` `deallocate_passives` |
| **สกิล** | `search_gems` `get_gem` `set_skill_group` `remove_skill_group` `set_main_skill` `rank_supports` |
| **ไอเทม** | `search_items` `search_affixes` `rank_uniques` `get_item` `equip_item` `unequip_item` |
| **ตั้งค่าการคำนวณ** | `search_config` `set_config` |

`load_build` รับชื่อบิลด์ในเครื่อง, export code หรือลิงก์จาก pobb.in, maxroll.gg, poe.ninja, pob.codes, poe2db.tw, pastebin.com และ rentry.co รวมถึงไฟล์ .build จาก Build Planner ในเกม ซึ่งเลือกเลเวลได้ แต่จะได้มาแค่ passive กับ gem ไม่มีของ

`set_skill_group` เลือกได้ว่ากลุ่มสกิลใช้กับ weapon set ไหน เช่นสกิลที่กดตอนสลับอาวุธ ค่าของสกิลนั้นจะคิดจากอาวุธและ passive ของ set นั้น

<details>
<summary>เรียกเครื่องมือเองจาก command line</summary>

มีไคลเอนต์ในตัว ซึ่งเปิดเซิร์ฟเวอร์แล้วคุยผ่าน MCP ให้ ไม่ต้องใช้ Claude

```powershell
pob2-mcp tools
```

```powershell
pob2-mcp call list_builds
```

แต่ละครั้งเริ่มจากบิลด์ว่าง ถ้าจะเรียกหลายคำสั่งกับบิลด์เดียว ให้ส่งบรรทัด `<เครื่องมือ> <json>` เข้า stdin

```powershell
@'
new_build {"class": "Ranger", "ascendancy": "Deadeye", "level": 92}
search_passives {"query": "evasion", "max_distance": 8, "limit": 3}
'@ | pob2-mcp call
```

</details>

<details>
<summary>ตัวแปรแวดล้อม</summary>

| ชื่อ | ความหมาย |
| --- | --- |
| `POB2_PATH` | โฟลเดอร์ PoB ถ้าไม่ได้อยู่ที่ค่าเริ่มต้น ชี้ไปที่ `src` ของ repo PoB ก็ได้ |
| `POB2_BUILDS` | โฟลเดอร์ Builds ถ้าไม่ได้อยู่ใน Documents |
| `POB2_LOG` | ตั้งเป็น `1` เพื่อดู log ของ PoB ทาง stderr |

</details>

## ข้อจำกัด

- แม่นเท่าที่ PoB คำนวณ modifier ที่ PoB ยังไม่รองรับจะไม่ถูกนับ และจะแจ้งใน `unsupported_modifiers`
- `rank_*` ลองทีละตัวเลือก จึงมองไม่เห็นคู่ที่ดีเมื่อใช้ร่วมกันเท่านั้น
- ไม่เตือนเมื่อมานาไม่พอใช้ ต้องเทียบ `ManaPerSecondCost` กับ `ManaRegenRecovery`
- ไม่มีราคาตลาด
- ยังไม่ได้ทดสอบการโหลดจากลิงก์กับเว็บจริง และการใส่ jewel, rune กับ flask

## พัฒนา

```powershell
git clone https://github.com/gan15932156/pob2-mcp
```

```powershell
cargo test
```

`tests/server.rs` เปิดเซิร์ฟเวอร์จริง จึงต้องมี PoB ในเครื่อง ถ้า build แล้วเจอ `LNK1104` แปลว่าโฟลเดอร์อยู่ลึกเกินไป ให้ย้ายไปที่สั้นลงหรือเติม `--target-dir "$env:TEMP\pob2-mcp-build"`

## เครดิต

สูตรและข้อมูลเกมทั้งหมดเป็นผลงานของ [Path of Building Community](https://github.com/PathOfBuildingCommunity) โปรเจกต์นี้ไม่ได้เกี่ยวข้องกับทีมนั้นหรือ Grinding Gear Games

## ไลเซนส์

[MIT](LICENSE)
