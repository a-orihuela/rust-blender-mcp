# What a bone is, by its name: whatever its prefix (mixamorig:Head) and the
# side at its end (hand.L, Hand_R).
import re


def is_part(name, part):
    return re.sub(r"[._ -](l|r|left|right)(\.\d+)?$", "", name.lower()).endswith(part)
