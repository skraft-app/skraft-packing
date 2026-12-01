# Closes __PATH__ without saving it, if it is the active model, a moment after this request
# returns: the harvest changes nothing worth keeping (scripts/packing-ocl.sh).
model = Sketchup.active_model
closed = !model.nil? && model.path.unicode_normalize(:nfc) == %q{__PATH__}.unicode_normalize(:nfc)
UI.start_timer(0.5, false) { model.close(true) } if closed
{ closed: closed }
