#!/usr/bin/env python3
"""Generate the Forever recipe catalog from the pinned DB2 subsets."""

import argparse
import csv
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "data/db2/wowforever-1.60.1.70707/crafting-catalog"
OUTPUT = ROOT / "src/lua_api/globals/profession_data/forever_data.rs"
# Enum.Profession from the pinned ProfessionConstantsDocumentation.lua.
PROFESSION_BY_SKILL_LINE = {129: 0, 164: 1, 165: 2, 171: 3, 185: 5, 186: 6, 197: 7, 202: 8}


def string(value):
    return json.dumps(value, ensure_ascii=False)


def number(row, field):
    return int(row[field] or 0)


def read_sources(manifest):
    tables = {}
    for name, metadata in manifest["sources"].items():
        path = DATA / metadata["subset"]
        if hashlib.sha256(path.read_bytes()).hexdigest() != metadata["subset_sha256"]:
            raise ValueError(f"{name} subset checksum mismatch")
        with path.open(encoding="utf-8-sig", newline="") as stream:
            tables[name] = list(csv.DictReader(stream))
    return tables


def index(rows, column="ID"):
    records = {number(row, column): row for row in rows}
    if len(records) != len(rows):
        raise ValueError(f"expected unique {column}")
    return records


def recipe_rows(tables, recipe_ids):
    ability = index(tables["SkillLineAbility"], "Spell")
    effects = index(tables["SpellEffect"], "SpellID")
    ingredients = index(tables["SpellReagents"], "SpellID")
    focuses = index(tables["SpellCastingRequirements"], "SpellID")
    totems = index(tables["SpellTotems"], "SpellID")
    cast_times = index(tables["SpellCastTimes"])
    names = index(tables["SpellName"])
    spells = index(tables["Spell"])
    misc = index(tables["SpellMisc"], "SpellID")
    items = index(tables["ItemSparse"])
    for recipe_id in sorted(recipe_ids):
        record = ability[recipe_id]
        effect, reagent = effects[recipe_id], ingredients[recipe_id]
        output_quantity = float(effect["EffectBasePointsF"])
        if (number(effect, "Effect") != 24 or number(effect, "EffectIndex") != 0
                or number(effect, "DifficultyID") != 0 or float(effect["Variance"]) != 0
                or not output_quantity.is_integer() or output_quantity <= 0):
            raise ValueError(f"unsupported output effect for recipe {recipe_id}")
        output_id = number(effect, "EffectItemType")
        slots = []
        for slot in range(8):
            item_id = number(reagent, f"Reagent_{slot}")
            count = number(reagent, f"ReagentCount_{slot}")
            if item_id or count:
                if item_id not in items or count <= 0:
                    raise ValueError(f"invalid reagent in recipe {recipe_id}, slot {slot}")
                slots.append(f"reagent({item_id}, {count})")
        focus = number(focuses[recipe_id], "RequiresSpellFocus") if recipe_id in focuses else 0
        tools = []
        if recipe_id in totems:
            for slot in range(2):
                if number(totems[recipe_id], f"Totem_{slot}"):
                    raise ValueError(f"unsupported exact tool item for recipe {recipe_id}")
                category = number(totems[recipe_id], f"RequiredTotemCategoryID_{slot}")
                if category:
                    tools.append(category)
        spell = spells[recipe_id]
        spell_misc = misc[recipe_id]
        cast_ms = number(cast_times[number(spell_misc, "CastingTimeIndex")], "Base")
        name = string(names[recipe_id]["Name_lang"])
        yield f"""ForeverRecipe {{
            recipe: RecipeEntry {{
                recipe_id: {recipe_id}, name: {name}, learned: false, craftable: false, difficulty: 0,
                category_id: {number(record, 'TradeSkillCategoryID')}, item_level: {number(items[output_id], 'ItemLevel')},
                output_item_id: {output_id}, output_quantity: {int(output_quantity)},
                reagents: &[{', '.join(slots)}],
            }},
            base_skill_line: {number(record, 'SkillLine')}, skill_up_line: {number(record, 'SkillupSkillLineID')},
            ability_id: {number(record, 'ID')}, required_rank: {number(record, 'MinSkillLineRank')},
            yellow: {number(record, 'TrivialSkillLineRankLow')}, gray: {number(record, 'TrivialSkillLineRankHigh')},
            skill_ups: {number(record, 'NumSkillUps')}, focus: {'Some(' + str(focus) + ')' if focus else 'None'},
            tools: &{tools}, cast_ms: {cast_ms},
            spell: SpellInfo {{name: {name}, subtext: {string(spell['NameSubtext_lang'])},
                icon_file_data_id: {number(spell_misc, 'SpellIconFileDataID')}, school_mask: {number(spell_misc, 'SchoolMask')},
                implicit_target: {number(effect, 'ImplicitTarget_0')}, attributes_9: Some({number(spell_misc, 'Attributes_9')})}},
            description: {string(spell['Description_lang'])},
        }},"""


def item_rows(tables):
    by_id = index(tables["Item"])
    fields = {
        "quality": "OverallQualityID", "item_level": "ItemLevel", "required_level": "RequiredLevel",
        "inventory_type": "InventoryType", "sell_price": "SellPrice", "stackable": "Stackable",
        "bonding": "Bonding", "expansion_id": "ExpansionID", "artifact_id": "ArtifactID",
        "gem_properties": "Gem_properties",
    }
    for row in sorted(tables["ItemSparse"], key=lambda row: number(row, "ID")):
        item_id = number(row, "ID")
        item = by_id[item_id]
        values = [f"name: {string(row['Display_lang'])}"]
        values += [f"{name}: {number(row, field)}" for name, field in fields.items()]
        values += [f"flags_{i}: Some({number(row, f'Flags_{i}') & 0xFFFFFFFF})" for i in (0, 1, 3)]
        values += [f"item_class: Some({number(item, 'ClassID')})", f"item_subclass: Some({number(item, 'SubclassID')})",
                   f"icon_file_data_id: {number(item, 'IconFileDataID')}"]
        for name, prefix, count in (("stat_percent_editor", "StatPercentEditor_", 10),
                                    ("stat_modifier_bonus_stat", "StatModifier_bonusStat_", 10),
                                    ("socket_types", "SocketType_", 3)):
            values.append(f"{name}: {[number(row, prefix + str(i)) for i in range(count)]}")
        yield f"{item_id}u32 => ItemInfo {{{', '.join(values)}}},"


def profession_rows(tables):
    ability_rows = tables["SkillLineAbility"]
    parents = {number(row, "SkillLine") for row in ability_rows}
    children = {number(row, "SkillupSkillLineID") for row in ability_rows} - {0} - parents
    skill_lines = index(tables["SkillLine"])
    for line in sorted(parents | children):
        row = skill_lines[line]
        parent = number(row, "ParentSkillLineID")
        base = parent if line in children else line
        yield f"""ProfessionInfo {{profession_id: {line}, profession: {PROFESSION_BY_SKILL_LINE[base]}, skill_line_id: {line},
            name: {string(row['DisplayName_lang'])}, parent_profession_name: {string(skill_lines[parent]['DisplayName_lang'] if parent else '')},
            skill_level: 1, max_skill_level: 75, skill_modifier: 0, icon: {number(row, 'SpellIconFileID')}}},"""


def category_rows(tables):
    for row in sorted(tables["TradeSkillCategory"], key=lambda row: number(row, "ID")):
        yield f"""ForeverCategory {{ category: RecipeCategory {{category_id: {number(row, 'ID')}, name: {string(row['Name_lang'])},
            parent_category_id: {number(row, 'ParentTradeSkillCategoryID')}, ui_order: {number(row, 'OrderIndex')}}},
            skill_line_id: {number(row, 'SkillLineID')}, }},"""


def id_name_rows(table):
    for row in sorted(table, key=lambda row: number(row, "ID")):
        yield f"({number(row, 'ID')}, {string(row['Name_lang'])}),"


def generate():
    manifest = json.loads((DATA / "provenance.json").read_text())
    if manifest["build"] != "1.60.1.70707":
        raise ValueError("unexpected Forever build")
    tables = read_sources(manifest)
    sections = [
        ("pub(super) static RECIPES: &[ForeverRecipe] = &[", recipe_rows(tables, manifest["recipe_ids"]), "];"),
        ("static PROFESSIONS: &[ProfessionInfo] = &[", profession_rows(tables), "];"),
        ("static CATEGORIES: &[ForeverCategory] = &[", category_rows(tables), "];"),
        ("static ITEMS: phf::Map<u32, ItemInfo> = phf::phf_map! {", item_rows(tables), "};"),
        ("static FOCUS_NAMES: &[(u32, &str)] = &[", id_name_rows(tables["SpellFocusObject"]), "];"),
        ("static TOOL_NAMES: &[(u32, &str)] = &[", id_name_rows(tables["TotemCategory"]), "];"),
    ]
    source = "// Generated by tools/gen_forever_crafting_catalog.py from pinned 70707 DB2 rows.\n\n"
    source += "\n\n".join("\n".join((header, *rows, footer)) for header, rows, footer in sections)
    return subprocess.run(["rustfmt", "--emit", "stdout", "--edition", "2024"],
                          input=source, text=True, capture_output=True, check=True).stdout


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare output to the checked-in catalog")
    args = parser.parse_args()
    generated = generate()
    if args.check:
        if OUTPUT.read_text() != generated:
            raise SystemExit(f"regenerate {OUTPUT.relative_to(ROOT)}")
    else:
        OUTPUT.write_text(generated)
