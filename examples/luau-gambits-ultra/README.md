# Gambits Ultra

Up to 60 gambit slots per character, and one screen to manage them.

- The first slots (as many as the character has licensed, at most 12) are the game's own active
  set. The rest belong to the mod. The list runs top to bottom, so slot 13 is tried only when
  slots 1 to 12 find nothing to do.
- The screen shows every slot of a character. You can edit slots, move them, switch them on or
  off, copy a slot or a whole list to another character, and save lists as named presets.
- The screen obeys the game's rules: an action must be known, and it must fit the condition.

The screen does not open while another mod's screen or the F5 Mods menu has the input.

The battle keeps running while the screen is open, but your character does not react to the
buttons.

## Controls

| Keyboard | Pad | Does |
|---|---|---|
| F2 | click both sticks | open or close |
| Up, Down | D-pad | choose a slot |
| Page Up, Page Down | LB, RB | page |
| Left, Right | D-pad | other character |
| Enter | the game's confirm button | edit: condition, then action |
| Space | X | slot on or off |
| G | Y | grab the slot, then move it with up and down |
| Tab | Start | options: copy, paste, insert, remove, presets, add the game's sets |
| Delete | | empty the slot |
| Esc | the game's cancel button | back |

## Settings

- **Extra gambit slots** (`enabled`): Off leaves only the game's 12 slots. Your lists are kept.
- **Gambit list length** (`length`): 12, 24, 36, 48 or 60. Slots above the limit are kept, not run.
- **Only gambits I own** (`owned`): Off offers every condition in the screen.

## Saves

The extra slots and presets are written next to the save (`FFXII_nnn.mods`) when you save the
game. The save itself holds only the game's own slots, so it still loads in the original game.

The mod cannot run together with Gambits Plus or Gambit Extra Sets, which use the same hooks.
Its options menu can add the game's sets 1 to 3 to the end of a list.
