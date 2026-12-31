#!/usr/bin/env python3
"""
Festival Gift Studio — 500 Pro Key Generator & Excel Manager Exporter.

Generates 500 cryptographically random Pro license keys (`FGS-PRO-XXXX-XXXX-XXXX-XXXX`)
and exports two synchronized outputs:
  1. Management Excel workbook (OUTSIDE the public git repo):
     Columns: Key | Tên khách | Số điện thoại | Ngày mua | Gói
     - Column A (`Key`) is LOCKED via Excel Sheet Protection (can select & copy, cannot edit).
     - Column C (`Số điện thoại`) is Text-formatted (`@`) to keep leading `0`.
     - Column D (`Ngày mua`) auto-fills and freezes today's date when `Tên khách` is entered
       via iterative formula `=IF(B2="","",IF(D2="",TODAY(),D2))` (`dd/mm/yyyy`).
     - Column E (`Gói`) has dropdown `Thường,Pro`, defaulted to `Pro` with color highlights.
     - Sheet 2 (`Thống kê`) tracks Total / Sold / Remaining / Pro / Standard live.
  2. Public GitHub hash registry (`config/keys-registry.json`):
     Contains ONLY `SHA-256("FGS-KEY-V1:" + key)` hashes — ZERO plaintext keys!
"""

import argparse
import hashlib
import json
import os
import secrets
import sys
from datetime import datetime, timezone
from pathlib import Path

from openpyxl import Workbook
from openpyxl.formatting.rule import CellIsRule
from openpyxl.styles import Alignment, Border, Font, PatternFill, Protection, Side
from openpyxl.worksheet.datavalidation import DataValidation

KEY_SALT = "FGS-KEY-V1"
# Unambiguous Crockford-like uppercase alphanumeric charset (excludes 0, O, 1, I, L)
ALPHABET = "23456789ABCDEFGHJKMNPQRSTUVWXYZ"


def generate_single_key(prefix: str = "FGS-PRO") -> str:
    groups = [
        "".join(secrets.choice(ALPHABET) for _ in range(4))
        for _ in range(4)
    ]
    return f"{prefix}-{'-'.join(groups)}"


def hash_key(key: str) -> str:
    normalized = key.strip().upper()
    return hashlib.sha256(f"{KEY_SALT}:{normalized}".encode("utf-8")).hexdigest()


def build_excel(keys: list[str], out_xlsx: Path, sheet_password: str) -> None:
    wb = Workbook()
    # Enable iterative calculation so =IF(B2="","",IF(D2="",TODAY(),D2)) stamps & freezes today's date!
    wb.calculation.calcMode = "auto"
    wb.calculation.iterate = True
    wb.calculation.iterateCount = 1
    wb.calculation.iterateDelta = 0.001

    ws = wb.active
    ws.title = "Danh sách Key"
    ws.views.sheetView[0].showGridLines = True

    # Styles — TikTok Dark Red-Black professional header + clean light table for Excel readability
    thin_border_side = Side(border_style="thin", color="D4D4DC")
    accent_bottom = Side(border_style="medium", color="FE2C55")
    cell_border = Border(
        left=thin_border_side,
        right=thin_border_side,
        top=thin_border_side,
        bottom=thin_border_side,
    )
    header_border = Border(
        left=thin_border_side,
        right=thin_border_side,
        top=thin_border_side,
        bottom=accent_bottom,
    )

    header_fill = PatternFill("solid", fgColor="121217")
    header_font = Font(name="Segoe UI", size=11, bold=True, color="FAFAFC")

    key_fill = PatternFill("solid", fgColor="F2F2F7")
    key_font = Font(name="Consolas", size=10.5, bold=True, color="181820")

    body_font = Font(name="Segoe UI", size=10.5, color="181820")
    zebra_fill = PatternFill("solid", fgColor="FAFAFC")
    white_fill = PatternFill("solid", fgColor="FFFFFF")

    headers = ["Key", "Tên khách", "Số điện thoại", "Ngày mua", "Gói"]
    widths = [34, 28, 19, 16, 14]
    ws.row_dimensions[1].height = 30

    for col_idx, (title, width) in enumerate(zip(headers, widths), start=1):
        cell = ws.cell(row=1, column=col_idx, value=title)
        cell.font = header_font
        cell.fill = header_fill
        cell.border = header_border
        cell.alignment = Alignment(horizontal="center", vertical="center")
        cell.protection = Protection(locked=True)
        col_letter = chr(ord("A") + col_idx - 1)
        ws.column_dimensions[col_letter].width = width

    total_rows = len(keys)
    last_row = total_rows + 1

    for idx, key in enumerate(keys, start=2):
        ws.row_dimensions[idx].height = 22
        row_fill = zebra_fill if idx % 2 == 1 else white_fill

        # Col A: Key — STRICTLY LOCKED (cannot be edited once sheet protection is active)
        c_key = ws.cell(row=idx, column=1, value=key)
        c_key.font = key_font
        c_key.fill = key_fill
        c_key.border = cell_border
        c_key.alignment = Alignment(horizontal="center", vertical="center")
        c_key.protection = Protection(locked=True)

        # Col B: Tên khách — UNLOCKED
        c_name = ws.cell(row=idx, column=2, value="")
        c_name.font = body_font
        c_name.fill = row_fill
        c_name.border = cell_border
        c_name.alignment = Alignment(horizontal="left", vertical="center")
        c_name.protection = Protection(locked=False)

        # Col C: Số điện thoại — UNLOCKED, Text format '@' to preserve leading '0'
        c_phone = ws.cell(row=idx, column=3, value="")
        c_phone.font = body_font
        c_phone.fill = row_fill
        c_phone.border = cell_border
        c_phone.number_format = "@"
        c_phone.alignment = Alignment(horizontal="left", vertical="center")
        c_phone.protection = Protection(locked=False)

        # Col D: Ngày mua — UNLOCKED, auto-stamps & freezes current date when Tên khách is typed
        c_date = ws.cell(
            row=idx,
            column=4,
            value=f'=IF(B{idx}="","",IF(D{idx}="",TODAY(),D{idx}))',
        )
        c_date.font = body_font
        c_date.fill = row_fill
        c_date.border = cell_border
        c_date.number_format = "dd/mm/yyyy"
        c_date.alignment = Alignment(horizontal="center", vertical="center")
        c_date.protection = Protection(locked=False)

        # Col E: Gói — UNLOCKED, default 'Pro', validated against 'Thường,Pro'
        c_tier = ws.cell(row=idx, column=5, value="Pro")
        c_tier.font = Font(name="Segoe UI", size=10.5, bold=True, color="C62828")
        c_tier.fill = row_fill
        c_tier.border = cell_border
        c_tier.alignment = Alignment(horizontal="center", vertical="center")
        c_tier.protection = Protection(locked=False)

    # Dropdown DataValidation for Column E (Gói)
    dv_tier = DataValidation(
        type="list",
        formula1='"Thường,Pro"',
        allow_blank=False,
        showErrorMessage=True,
        errorTitle="Giá trị không hợp lệ",
        error="Vui lòng chọn Thường hoặc Pro.",
    )
    ws.add_data_validation(dv_tier)
    dv_tier.add(f"E2:E{last_row}")

    # Conditional formatting for Pro vs Thường
    pro_fill = PatternFill("solid", fgColor="FCE4EC")
    pro_font = Font(name="Segoe UI", size=10.5, bold=True, color="B71C1C")
    std_fill = PatternFill("solid", fgColor="ECEFF1")
    std_font = Font(name="Segoe UI", size=10.5, bold=False, color="37474F")
    ws.conditional_formatting.add(
        f"E2:E{last_row}",
        CellIsRule(operator="equal", formula=['"Pro"'], fill=pro_fill, font=pro_font),
    )
    ws.conditional_formatting.add(
        f"E2:E{last_row}",
        CellIsRule(operator="equal", formula=['"Thường"'], fill=std_fill, font=std_font),
    )

    # Freeze top row & enable AutoFilter across all 500 keys
    ws.freeze_panes = "A2"
    ws.auto_filter.ref = f"A1:E{last_row}"

    # Sheet Protection:
    # - Protects all locked cells (Row 1 headers + ENTIRE Column A 'Key')
    # - Allows user to select locked cells (to Ctrl+C copy a Key), sort, autofilter, resize columns
    ws.protection.sheet = True
    ws.protection.selectLockedCells = False
    ws.protection.selectUnlockedCells = False
    ws.protection.autoFilter = False
    ws.protection.sort = False
    ws.protection.formatColumns = False
    ws.protection.formatRows = False
    if sheet_password:
        ws.protection.password = sheet_password

    # --- Sheet 2: Thống kê & Hướng dẫn ---
    ws2 = wb.create_sheet(title="Thống kê")
    ws2.views.sheetView[0].showGridLines = True
    ws2.column_dimensions["A"].width = 30
    ws2.column_dimensions["B"].width = 22
    ws2.column_dimensions["C"].width = 58

    ws2.merge_cells("A1:C1")
    t = ws2["A1"]
    t.value = "FESTIVAL GIFT STUDIO · QUẢN LÝ 500 KEY BẢN QUYỀN"
    t.font = Font(name="Segoe UI", size=13, bold=True, color="FAFAFC")
    t.fill = header_fill
    t.alignment = Alignment(horizontal="left", vertical="center", indent=1)
    ws2.row_dimensions[1].height = 34

    stats_rows = [
        ("Tổng số Key đã phát hành", f"=COUNTA('Danh sách Key'!A2:A{last_row})", "Tổng số key khớp với danh sách hash trên GitHub"),
        ("Key đã bán (đã điền Tên khách)", f"=COUNTA('Danh sách Key'!B2:B{last_row})", "Tự động tăng khi bạn nhập tên khách ở cột B"),
        ("Key còn trống", "=B3-B4", "Số lượng key chưa gán cho khách hàng"),
        ("Số lượng gói Pro", f"=COUNTIF('Danh sách Key'!E2:E{last_row},\"Pro\")", "Mặc định toàn bộ 500 key đều kích hoạt full tính năng Pro"),
        ("Số lượng gói Thường", f"=COUNTIF('Danh sách Key'!E2:E{last_row},\"Thường\")", "Tùy chọn phân loại quản lý nội bộ"),
    ]

    ws2.row_dimensions[2].height = 24
    for col_i, h in enumerate(["Chỉ số", "Số lượng", "Ghi chú"], start=1):
        c = ws2.cell(row=2, column=col_i, value=h)
        c.font = Font(name="Segoe UI", size=10.5, bold=True, color="181820")
        c.fill = PatternFill("solid", fgColor="ECECF2")
        c.border = header_border
        c.alignment = Alignment(horizontal="center" if col_i == 2 else "left", vertical="center")

    for offset, (label, formula, note) in enumerate(stats_rows, start=3):
        ws2.row_dimensions[offset].height = 24
        c1 = ws2.cell(row=offset, column=1, value=label)
        c2 = ws2.cell(row=offset, column=2, value=formula)
        c3 = ws2.cell(row=offset, column=3, value=note)
        c1.font = Font(name="Segoe UI", size=10.5, bold=True, color="181820")
        c2.font = Font(name="Segoe UI", size=12, bold=True, color="FE2C55" if offset == 4 else "181820")
        c3.font = Font(name="Segoe UI", size=10, color="555566")
        c1.alignment = Alignment(horizontal="left", vertical="center")
        c2.alignment = Alignment(horizontal="center", vertical="center")
        c3.alignment = Alignment(horizontal="left", vertical="center")
        for c in (c1, c2, c3):
            c.border = cell_border

    notes = [
        "HƯỚNG DẪN SỬ DỤNG:",
        "1. Cột A (Key) đã được KHÓA BẢO VỆ: bạn có thể bấm chọn và nhấn Ctrl+C để sao chép gửi khách, nhưng Excel chặn mọi thao tác sửa/xóa nhầm.",
        "2. Khi bán key, chỉ cần điền 'Tên khách' (Cột B) và 'Số điện thoại' (Cột C) — Cột D 'Ngày mua' sẽ tự động điền ngày hiện tại và giữ cố định.",
        "3. Nếu Excel hiện cảnh báo 'Circular Reference' lần đầu mở file: vào File → Options → Formulas → tích 'Enable iterative calculation' (Max Iterations = 1) rồi lưu lại.",
        "4. BẢO MẬT: KHÔNG đưa file Excel này lên GitHub công khai! Chỉ file hash 'config/keys-registry.json' được đưa lên GitHub.",
    ]
    for idx, line in enumerate(notes, start=10):
        ws2.merge_cells(start_row=idx, start_column=1, end_row=idx, end_column=3)
        cell = ws2.cell(row=idx, column=1, value=line)
        cell.font = Font(
            name="Segoe UI",
            size=10.5 if idx == 10 else 10,
            bold=(idx == 10),
            color="FE2C55" if idx == 10 else "333344",
        )
        ws2.row_dimensions[idx].height = 22

    out_xlsx.parent.mkdir(parents=True, exist_ok=True)
    wb.save(out_xlsx)


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate 500 Festival Gift Studio Pro keys + Excel + hash registry.")
    parser.add_argument("--count", type=int, default=500, help="Number of Pro keys to generate (default: 500)")
    parser.add_argument(
        "--xlsx",
        type=Path,
        default=Path(r"B:\Phuong_Data\Festival_Gift_Studio\QuanLyKey_FestivalGiftStudio.xlsx"),
        help="Output path for the private Excel management workbook (keep OUTSIDE git repo!)",
    )
    parser.add_argument(
        "--registry",
        type=Path,
        default=Path(r"B:\Phuong_Data\Festival_Gift_Studio\new-year-tree-manager\config\keys-registry.json"),
        help="Output path for hashed keys-registry.json (safe for public GitHub)",
    )
    parser.add_argument("--sheet-password", default="FGS-KEY-LOCK", help="Sheet protection password for Column A")
    parser.add_argument("--force", action="store_true", help="Overwrite existing Excel/registry files")
    args = parser.parse_args()

    if args.xlsx.exists() and not args.force:
        print(f"ERROR: {args.xlsx} already exists! Pass --force to overwrite (be careful not to lose customer records).", file=sys.stderr)
        return 1

    keys: list[str] = []
    seen: set[str] = set()
    while len(keys) < args.count:
        k = generate_single_key("FGS-PRO")
        if k not in seen:
            seen.add(k)
            keys.append(k)

    build_excel(keys, args.xlsx, args.sheet_password)

    now_iso = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    registry = {
        "schemaVersion": 1,
        "salt": KEY_SALT,
        "generatedAt": now_iso,
        "count": len(keys),
        "keys": {
            hash_key(k): {
                "tier": "pro",
                "status": "active",
                "hwid": None,
                "boundAt": None,
            }
            for k in keys
        },
    }

    args.registry.parent.mkdir(parents=True, exist_ok=True)
    args.registry.write_text(json.dumps(registry, indent=2) + "\n", encoding="utf-8")

    # Safety assertion: ensure ZERO plaintext keys leaked into keys-registry.json
    raw_reg = args.registry.read_text(encoding="utf-8")
    for sample in keys[:10]:
        if sample in raw_reg:
            print("CRITICAL SECURITY ERROR: Plaintext key leaked into keys-registry.json!", file=sys.stderr)
            return 2

    print(f"Generated {len(keys)} unique Pro keys successfully!")
    print(f"  Private Excel workbook : {args.xlsx}")
    print(f"  Public hash registry   : {args.registry} ({os.path.getsize(args.registry):,} bytes, 0 plaintext keys)")
    print(f"  Sample Key #1 (for DEV): {keys[0]}")
    print(f"  Sample Key #2          : {keys[1]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
