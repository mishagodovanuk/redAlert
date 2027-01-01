"""The addresses of a domain. Change it into what you need.

Try it: python main.py --try domain example.com
"""

import socket

import osint_script as osint


@osint.lookup("domain")
def addresses(query):
    try:
        answers = socket.getaddrinfo(query.value, None)
    except socket.gaierror as error:
        if error.errno == socket.EAI_NONAME:
            return  # there is no such name: finding nothing is no error
        raise  # it could not be checked, which is something else
    for address in sorted({a[4][0] for a in answers}):
        yield osint.Entity("ip", address, relation="resolves_to")


osint.run()
