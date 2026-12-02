#include "Bridge.h"
#include <Python/Python.h>
#include <string.h>

static OFAHost host;

static PyObject *emit(PyObject *self, PyObject *args) {
    const char *text;
    if (!PyArg_ParseTuple(args, "s", &text)) return NULL;
    host.emit(text);
    Py_RETURN_NONE;
}

static PyObject *javascript(PyObject *self, PyObject *args) {
    const char *code;
    if (!PyArg_ParseTuple(args, "s", &code)) return NULL;
    char *out;
    Py_BEGIN_ALLOW_THREADS
    out = host.javascript(code);
    Py_END_ALLOW_THREADS
    PyObject *result = PyUnicode_FromString(out ? out : "{\"error\":\"nothing came back\"}");
    free(out);
    return result;
}

static PyObject *canceled(PyObject *self, PyObject *args) {
    const char *id;
    if (!PyArg_ParseTuple(args, "s", &id)) return NULL;
    return PyBool_FromLong(host.canceled(id));
}

static PyMethodDef methods[] = {
    {"emit", emit, METH_VARARGS, NULL},
    {"javascript", javascript, METH_VARARGS, NULL},
    {"canceled", canceled, METH_VARARGS, NULL},
    {NULL, NULL, 0, NULL},
};
static struct PyModuleDef module = {PyModuleDef_HEAD_INIT, "_ofa", NULL, -1, methods, NULL, NULL, NULL, NULL};
static PyObject *make_module(void) { return PyModule_Create(&module); }

const char *ofa_start(OFAHost h, const char *home, const char *paths, const char *cache) {
    host = h;
    if (PyImport_AppendInittab("_ofa", make_module) < 0) return "the bridge";
    PyPreConfig pre;
    PyPreConfig_InitIsolatedConfig(&pre);
    pre.utf8_mode = 1;
    PyStatus s = Py_PreInitialize(&pre);
    if (PyStatus_Exception(s)) return s.err_msg;
    PyConfig c;
    PyConfig_InitIsolatedConfig(&c);
    c.write_bytecode = 1;
    c.buffered_stdio = 0;
    c.install_signal_handlers = 0;
    c.use_system_logger = 1;
    s = PyConfig_SetBytesString(&c, &c.home, home);
    // The app's own folder cannot be written to; without this every start is slow.
    if (!PyStatus_Exception(s)) s = PyConfig_SetBytesString(&c, &c.pycache_prefix, cache);
    if (!PyStatus_Exception(s)) s = Py_InitializeFromConfig(&c);
    PyConfig_Clear(&c);
    if (PyStatus_Exception(s)) return s.err_msg ? s.err_msg : "Python";
    // Starting computes the list of folders, so ours are added afterwards: in front,
    // in the order given, newest engine first.
    PyObject *path = PySys_GetObject("path");
    char *all = strdup(paths), *rest = all, *p;
    for (Py_ssize_t at = 0; (p = strsep(&rest, "\n"));) {
        if (!*p) continue;
        PyObject *folder = PyUnicode_DecodeFSDefault(p);
        if (folder) PyList_Insert(path, at++, folder);
        Py_XDECREF(folder);
    }
    free(all);
    // Others may run Python threads while this one waits.
    PyEval_SaveThread();
    return NULL;
}

char *ofa_call(const char *name, const char *json) {
    PyGILState_STATE g = PyGILState_Ensure();
    char *result = NULL;
    PyObject *engine = PyImport_ImportModule("engine");
    PyObject *out = engine ? PyObject_CallMethod(engine, "call", "ss", name, json) : NULL;
    const char *text = out ? PyUnicode_AsUTF8(out) : NULL;
    if (text) result = strdup(text);
    if (PyErr_Occurred()) PyErr_Print();
    Py_XDECREF(out);
    Py_XDECREF(engine);
    PyGILState_Release(g);
    return result;
}
