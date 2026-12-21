FROM python:3.13-slim
WORKDIR /mock
RUN mkdir /data && chown 65532:65532 /data
COPY mock.py products.json ./
COPY images/ ./images/
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["python", "-u", "/mock/mock.py"]
