# G9 verify driver — exception-token identity (close-by-verification).
#
# The fix (commit cd57fd0, apx_exc! OnceLock park) is already on the base; this
# driver only pins the contract: two reads of the same token must be the same
# object, exactly like Py_None.
import g9_excidentity

print("G9", g9_excidentity.identity())
